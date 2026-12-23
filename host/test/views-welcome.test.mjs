import assert from 'node:assert/strict';
import { cpSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

const fixture = resolve('test/views-welcome-fixture');
const extensionId = 'fixture.views-welcome';
const text = value => ({ parts: [{ text: value }] });

test('empty views get texts, buttons and links from extensions', async t => {
  const h = await launch(t, project(t), fixture);
  const { items } = await h.next('viewsWelcome');
  assert.deepEqual(items.map(({ view, group, order, enabled }) => [view, group, order, enabled]), [
    ['welcome.tasks', undefined, undefined, true],
    ['welcome.account', undefined, undefined, true],
    ['workbench.explorer.emptyView', '2_open', 2, true],
    ['workbench.scm', undefined, undefined, false],
    ['workbench.debug.welcome', '4_debug', 1, true],
    ['workbench.view.testing', undefined, undefined, true],
  ]);
  const [first, button, links] = items[0].lines;
  assert.deepEqual(first, { button: false, nodes: [text('There are no tasks yet.')] });
  const [icon, label] = button.nodes[0].parts;
  assert.deepEqual([button.button, icon.iconId, label], [true, 'add', { text: ' Add Task' }]);
  assert.deepEqual(links, { button: false, nodes: [
    text('Read '),
    { ...text('the guide'), href: 'https://example.com/guide', title: 'Open the guide' },
    text(' first, or '),
    { ...text('add two tasks'), href: 'command:welcome.add?%5B2%5D' },
    text('.'),
  ] });
  const [localized] = items[3].lines;
  assert.deepEqual(localized.nodes[0].parts.map(part => part.text ?? part.iconId),
    ['This folder has no ', 'git-branch', ' repository. ', 'lock', ' ']);
  assert.equal(localized.nodes[1].href, 'command:welcome.signIn');
  await h.stop();
});

test('links run commands with arguments, and the content follows context keys', async t => {
  const h = await launch(t, project(t), fixture);
  await h.next('viewsWelcome');
  const show = viewId => h.send({ type: 'showContributedView', extensionId, viewId, tree: true });
  const tree = async (id, done) => {
    for (;;) {
      const { tree } = await h.next('tree');
      if (tree.id === id && done(tree)) return tree;
    }
  };
  const follow = href => h.send({ type: 'welcomeLink', href });
  show('welcome.tasks');
  assert.deepEqual((await tree('welcome.tasks', tree => tree.empty)).rows, []);
  follow('command:welcome.add?%5B2%5D');
  const { empty, rows } = await tree('welcome.tasks', tree => tree.rows.length);
  assert.deepEqual([empty, rows.map(row => row.label)], [undefined, ['Task 1', 'Task 2']]);
  h.command('welcome.clear');
  await tree('welcome.tasks', tree => tree.empty);

  show('welcome.account');
  assert.equal((await h.next('viewOpenFailed')).viewId, 'welcome.account');
  follow('command:welcome.signIn');
  const { items } = await h.next('viewsWelcome');
  assert.ok(!items.some(item => item.view === 'welcome.account'));
  assert.ok(items.find(item => item.view === 'workbench.scm').enabled);
  assert.equal((await h.next('viewProvided')).viewId, 'welcome.account');
  follow('https://example.com/guide');
  const request = await h.next('openExternal');
  assert.equal(request.url, 'https://example.com/guide');
  h.result(request, null);
  await h.stop();
});

test('a place in the view needs the proposed API', async t => {
  const dir = project(t);
  const copy = join(dir.dir, 'extension');
  cpSync(fixture, copy, { recursive: true });
  const file = join(copy, 'package.json');
  const manifest = JSON.parse(readFileSync(file, 'utf8'));
  delete manifest.enabledApiProposals;
  writeFileSync(file, JSON.stringify(manifest));
  const h = await launch(t, dir, copy);
  const { items } = await h.next('viewsWelcome');
  assert.ok(items.length === 6 && items.every(item => !('group' in item) && !('order' in item)));
  await h.stop();
});
