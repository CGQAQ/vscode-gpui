import assert from 'node:assert/strict';
import { rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function open(t, lazy) {
  const p = project(t);
  const h = await launch(t, p, 'test/timeline-fixture', ...(lazy ? [lazy(p)] : []));
  const send = (op, fields = {}) => h.send({ type: 'timeline', id: 1, op, ...fields });
  const cmd = name => h.command('historyTest.' + name);
  async function next(predicate = () => true) {
    for (;;) {
      const snapshot = await h.next('timeline');
      if (!snapshot.loading && predicate(snapshot)) return snapshot;
    }
  }
  send('observe', { path: p.path, pageSize: 40 });
  const first = await next(s => s.items.length);
  return { p, h, send, cmd, next, first };
}

test('onView activation, schemes, sorted sources, resource labels, opaque commands and single-use cursors', async t => {
  const { h, send, cmd, next, first } = await open(t);
  assert.equal(first.items.length, 1);
  const [row] = first.items;
  assert.equal(row.label, 'Saved test.js #1');
  assert.equal(row.iconId, 'history');
  assert.equal(row.description, 'Workspace');
  assert.match(row.tooltip, /Recent version.*Snapshots/);
  assert.doesNotMatch(JSON.stringify(first), /historyTest|private|offset/);
  assert.equal(first.more, true);
  send('open', { action: row.action });
  assert.deepEqual(await h.message(), [true, true, true, row.label]);
  cmd('another');
  assert.deepEqual((await next()).items.map(i => i.label), ['Latest', row.label]);
  cmd('many');
  assert.equal(await h.message(), 'ready');
  send('more');
  const page = await next();
  assert.equal(page.more, false);
  assert.equal(page.items.length, 43);
  assert.equal(page.items[2].label, 'snapshot.txt');
  assert.equal(page.items[2].action, undefined);
  send('more');
  send('refresh');
  // An exhausted 'more' can publish the unchanged last page before
  // 'refresh' starts. Only the refreshed first page has a cursor again.
  const fresh = await next(snapshot => snapshot.more);
  assert.equal(fresh.items[1].label, 'Saved test.js #3');
  cmd('calls');
  assert.deepEqual(await h.message(), [
    ['test.js', null, 40, false], ['test.js', 'offset', 40, false], ['test.js', null, 42, true],
  ]);
  send('open', { action: row.action });
  send('open', { action: fresh.items[1].action });
  assert.deepEqual(await h.message(), [true, true, true, 'Saved test.js #3']);
  await h.stop();
});

test('URI filters, scoped changes and provider disposal preserve a workspace registration with the same id', async t => {
  const { h, cmd, send, next } = await open(t);
  cmd('workspace');
  cmd('unrelated');
  cmd('change');
  assert.equal((await next()).items[0].label, 'Saved test.js #2');
  cmd('dispose');
  assert.deepEqual((await next()).items, []);
  send('observe', { id: 2, forWorkspace: true });
  assert.equal((await next()).items[0].label, 'Whole workspace #3');
  cmd('workspace');
  assert.equal((await next()).items[0].label, 'Whole workspace #4');
  cmd('disposeWorkspace');
  assert.deepEqual((await next()).items, []);
  await h.stop();
});

test('file changes and hiding cancel providers, reject stale actions and discard late pages', async t => {
  const { h, cmd, send, next, p, first } = await open(t);
  cmd('delay');
  assert.deepEqual(await h.message(), ['waiting', 'test.js']);
  send('observe', { id: 2, path: join(p.root, 'next.ts') });
  assert.deepEqual(await h.message(), ['cancelled', 'test.js']);
  assert.deepEqual(await h.message(), ['waiting', 'next.ts']);
  send('observe', { id: 3 });
  assert.deepEqual(await h.message(), ['cancelled', 'next.ts']);
  cmd('release');
  assert.equal(await h.message(), 'released');
  send('observe', { id: 4, path: p.path });
  const latest = await next();
  assert.equal(latest.id, 4);
  assert.equal(latest.items[0].label, 'Saved test.js #4');
  send('open', { action: first.items[0].action });
  send('open', { id: 4, action: first.items[0].action });
  send('open', { id: 4, action: latest.items[0].action });
  assert.deepEqual(await h.message(), [true, true, true, latest.items[0].label]);
  await h.stop();
});

test('a failed provider cannot suppress another provider or its commands', async t => {
  const { h, cmd, send, next, first } = await open(t);
  cmd('fail');
  assert.deepEqual((await next()).items, first.items);
  send('open', { action: first.items[0].action });
  assert.deepEqual(await h.message(), [true, true, true, first.items[0].label]);
  assert.match(await h.stop(), /Timeline provider fail failed: provider stopped/);
});

test('two rows with resources are compared, the older one first', async t => {
  const { h, cmd, send, next, p } = await open(t);
  writeFileSync(join(p.root, 'snapshot.txt'), 'saved');
  cmd('pair');
  const { items } = await next(s => s.items.length === 3);
  assert.deepEqual(items.map(item => item.comparable), [true, true, false]);
  const [newer, older, bare] = items.map(item => item.key);
  // Nothing happens without two rows that have a resource.
  for (const keys of [undefined, [older], [bare, newer], [older, -1]]) send('compare', { keys });
  send('compare', { keys: [older, newer] });
  const diff = await h.next('diff');
  assert.deepEqual([diff.before, diff.after, diff.title],
    ['saved', 'source', `snapshot.txt (Older) ↔ test.js (${items[0].label})`]);
  h.result(diff);

  // The window compares one of them with what only it knows.
  for (const key of [bare, -1, older]) send('read', { key });
  const { id, uri, ...text } = await h.next('timelineText');
  assert.match(uri, /^file:.*\/snapshot\.txt$/);
  assert.deepEqual(text, { type: 'timelineText', key: older, name: 'snapshot.txt', label: 'Older', text: 'saved', encoding: 'utf8' });
  rmSync(join(p.root, 'snapshot.txt'));
  send('read', { key: older });
  const lost = await h.next('timelineText');
  assert.equal(lost.text, undefined);
  assert.match(lost.error, /ENOENT/);
  await h.stop();
});

test('activation rechecks a disposed timeline command before invocation', async t => {
  const { h, cmd, send, next } = await open(t, p => {
    writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
      publisher: 'gpui', name: 'lazy-timeline', version: '1.0.0', engines: { vscode: '^1.90.0' },
      main: './lazy.cjs', contributes: { commands: [{ command: 'lazyTimeline', title: 'Lazy' }] },
    }));
    writeFileSync(join(p.dir, 'lazy.cjs'), `
      const v = require('vscode');
      exports.activate = async () => {
        v.commands.registerCommand('lazyTimeline', () => v.window.showInformationMessage('"unexpected"'));
        v.commands.registerCommand('lazyDone', () => v.window.showInformationMessage('"done"'));
        await v.commands.executeCommand('historyTest.dispose');
      };
    `);
    return p.dir;
  });
  cmd('lazy');
  const fresh = await next();
  send('open', { action: fresh.items[0].action });
  assert.deepEqual((await next()).items, []);
  h.command('lazyDone');
  assert.equal(await h.message(), 'done');
  await h.stop();
});

test('timeline commands forward file URIs and built-in diff actions open actual comparison contents', async t => {
  const { h, cmd, send, next, p } = await open(t);
  cmd('pin');
  assert.deepEqual(await h.next('timelineCommand'), { type: 'timelineCommand', id: 'files.openTimeline', path: p.path });
  for (const id of ['timeline.focus', 'timeline.refresh', 'timeline.toggleFollowActiveEditor', 'timeline.showWorkspaceTimeline']) {
    h.command(id);
    assert.deepEqual(await h.next('timelineCommand'), { type: 'timelineCommand', id });
  }
  writeFileSync(join(p.root, 'snapshot.txt'), 'saved');
  cmd('diff');
  const row = (await next()).items[0];
  send('open', { action: row.action });
  const diff = await h.next('diff');
  assert.deepEqual([diff.before, diff.after, diff.title], ['saved', 'source', 'Saved comparison']);
  h.result(diff);
  await h.stop();
});

test('a pending source does not prevent paging another provider', async t => {
  const { h, cmd, send } = await open(t);
  cmd('block');
  assert.equal(await h.message(), 'blocked');
  const pending = await h.next('timeline');
  assert.equal(pending.loading, true);
  assert.equal(pending.more, true);
  send('more');
  let older;
  do { older = await h.next('timeline'); } while (older.items.length < 2);
  assert.equal(older.loading, true);
  assert.equal(older.more, false);
  assert.equal(older.items[1].label, 'snapshot.txt');
  send('observe', { id: 2 });
  await h.stop();
});

test('refresh invalidates old actions immediately and a provider-free refresh ends the loading state', async t => {
  const { h, cmd, send, first, next } = await open(t);
  cmd('delay');
  assert.deepEqual(await h.message(), ['waiting', 'test.js']);
  const stale = await h.next('timeline');
  assert.equal(stale.loading, true);
  assert.equal(stale.items[0].label, first.items[0].label);
  assert.equal(stale.items[0].action, undefined);
  send('open', { action: first.items[0].action });
  cmd('release');
  assert.equal(await h.message(), 'released');
  await next();
  cmd('dispose');
  assert.deepEqual((await next()).items, []);
  send('refresh');
  assert.deepEqual(await h.next('timeline'), { type: 'timeline', id: 1, loading: false, more: false, items: [], sources: [['ignored', 'Ignored']], workspace: true });
  await h.stop();
});

test('a source that is left out is not asked, and pages say how far back they go', async t => {
  const { h, send, cmd, next, first } = await open(t);
  const [row] = first.items;
  assert.deepEqual(first.sources, [['test', 'Snapshots'], ['ignored', 'Ignored']]);
  assert.equal(first.until, row.timestamp);
  cmd('another');
  await next(page => page.items.length === 2);
  cmd('calls');
  await h.message();
  send('exclude', { sources: ['test'] });
  let page = await next(page => page.items.length === 1);
  assert.deepEqual([page.items[0].label, page.more, page.until], ['Latest', false, undefined]);
  cmd('change');
  send('refresh');
  page = await next(page => page.items.length);
  assert.equal(page.items.length, 1);
  cmd('calls');
  assert.deepEqual(await h.message(), []);
  send('exclude', { sources: [] });
  page = await next(page => page.items.length === 2);
  assert.equal(page.items[1].label, 'Saved test.js #2');
  send('more');
  page = await next(page => !page.more);
  assert.equal(page.until, undefined);
  await h.stop();
});
