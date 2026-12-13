import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function setup(t, p = project(t)) {
  const h = await launch(t, p, resolve('test/resource-label-fixture'));
  const tabs = [];
  const command = (id, ...args) => h.send({ type: 'command', id: 'test.labels' + id, args });
  const publish = () => h.send({ type: 'tabs', tabs, active: tabs.length - 1 });
  async function opened() {
    const doc = await h.next('virtualDocument');
    tabs.push({ id: 'label-' + doc.model, kind: 'virtual', uri: doc.uri, title: doc.title });
    publish();
    h.send({ type: 'virtualSelection', uri: doc.uri, version: doc.version, anchor: doc.anchor, activePosition: doc.activePosition });
    h.result(doc);
    return doc;
  }
  return { h, tabs, command, publish, opened };
}

test('live formatters refresh active and inactive tab labels without replacing the virtual models', async t => {
  const { h, tabs, command, publish, opened } = await setup(t);
  command('Pair');
  const docs = [await opened(), await opened()];
  assert.deepEqual(docs.map(d => d.title), ['readme.base', 'readme.base']);
  assert.equal(docs[0].resourceLabel, 'Static/north/one/readme.base');
  assert.equal(docs[1].description, 'Static/south/two.base');
  for (const [action, prefix, suffix] of [['Install', 'Workspace', 'live'], ['Remove', 'Static', 'base']]) {
    command(action);
    const { labels } = await h.next('virtualLabels');
    assert.deepEqual(labels, docs.map(({ uri, model }, i) => {
      const path = prefix + (i ? '/south/two' : '/north/one');
      return { uri, model, title: 'readme.' + suffix, resourceLabel: path + '/readme.' + suffix, description: path + '.' + suffix };
    }));
    for (const [i, label] of labels.entries()) tabs[i].title = label.title;
    publish();
    command('Inspect');
    assert.deepEqual(await h.message(), {
      names: labels.map(l => l.title), active: docs[1].uri, selected: 'Con',
    });
  }
  assert.ok(!h.pendingTypes().includes('virtualDocument'));
  await h.stop();
});

test('authority globs, query tokens, separators and explicit editor names use Code OSS formatting', async t => {
  const { h, command, opened } = await setup(t);
  command('Open', 'bundle://team+west/folder/note?%7B%22rev%22%3A%22v2%22%7D', 'Review');
  const doc = await opened();
  assert.equal(doc.title, 'Review');
  assert.equal(doc.resourceLabel, 'Project/west/folder/note');
  command('Install', { authority: 'TEAM+WEST', formatting: {
    label: '${scheme}/${authoritySuffix}${path} @${query.rev}', separator: '\\', stripPathSegments: 1,
  } });
  const change = (await h.next('virtualLabels')).labels[0];
  assert.equal(change.title, 'Review');
  assert.equal(change.resourceLabel, 'bundle\\west\\note @v2');
  command('Remove');
  const restore = (await h.next('virtualLabels')).labels[0];
  assert.equal(restore.title, 'Review');
  assert.equal(restore.resourceLabel, doc.resourceLabel);
  await h.stop();
});

test('the profile remembers registered formatters across extension host restarts', async t => {
  const p = project(t);
  const first = await setup(t, p);
  first.command('Open', 'bundle://east/file');
  await first.opened();
  first.command('Install');
  await first.h.next('virtualLabels');
  await first.h.stop();
  const next = await setup(t, p);
  next.command('Open', 'bundle://east/another');
  const restored = await next.opened();
  assert.equal(restored.title, 'another.live');
  assert.equal(restored.resourceLabel, 'Workspace/east/another.live');
  await next.h.stop();
});
