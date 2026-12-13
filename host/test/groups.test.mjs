import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { test } from 'node:test';
import { resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

async function setup(t, ...extra) {
  const p = project(t);
  const h = await launch(t, p, resolve('test/fixture'), resolve('test/tabs-fixture'), ...extra);
  const file = title => ({ id: title, kind: 'text', title, path: resolve(p.root, title) });
  const left = file('left.txt');
  const right = file('right.txt');
  const other = file('other.txt');
  const document = (tab, active) => h.send({
    type: 'document', path: tab.path, languageId: 'plaintext', text: 'text', active, dirty: !!tab.dirty, version: 1,
  });
  const tabs = (active, tabs, ...layout) => h.send({
    type: 'tabs', active, tabs,
    groups: layout.map(([active, ...indices], i) => ({ active, indices, id: i + 1 })),
  });
  async function live() {
    h.command('test.liveGroups');
    const { text } = await h.next('message');
    assert.match(text, /^Live groups /);
    return JSON.parse(text.slice('Live groups '.length));
  }
  async function changes() {
    h.command('tabs.groups');
    return h.message();
  }
  return { h, left, right, other, tabs, document, live, changes };
}

test('Groups track independent selected tabs, dirty state and focus with interleaved global indices', async t => {
  const { h, left, right, other, tabs, document, live, changes } = await setup(t);
  await changes();
  document(left, true);
  tabs(0, [left], [0, 0]);
  tabs(1, [left, right, other], [0, 0, 2], [1, 1]);
  document(right, true);
  document(other, false);
  assert.deepEqual(await live(), {
    groups: [[1, false, left.title, [left.title, other.title]], [2, true, right.title, [right.title]]],
    visible: [[1, left.title], [2, right.title]], active: right.title,
  });
  assert.deepEqual(await changes(), { changes: [['opened', 2], ['changed', 1]], active: 2, dirty: [false, false] });
  right.dirty = true;
  tabs(2, [left, right, other], [2, 0, 2], [1, 1]);
  document(other, true);
  document(right, false);
  assert.deepEqual(await live(), {
    groups: [[1, true, other.title, [left.title, other.title]], [2, false, right.title, [right.title]]],
    visible: [[1, other.title], [2, right.title]], active: other.title,
  });
  assert.deepEqual(await changes(), { changes: [['changed', 1]], active: 1, dirty: [false, true] });
  // Replaying the same snapshot should not emit any group or column changes.
  tabs(2, [left, right, other], [2, 0, 2], [1, 1]);
  assert.deepEqual((await changes()).changes, []);
  await h.stop();
});

test('Closing one group targets only its members, preserves the other editor and moves its view column', async t => {
  const { h, left, right, other, tabs, document, live, changes } = await setup(t);
  tabs(1, [left, right, other], [0, 0, 2], [1, 1]);
  document(left, false);
  document(right, true);
  await changes();
  const close = index => h.send({ type: 'command', id: 'tabs.closeGroup', args: [index] });
  close(1);
  const cancel = await h.next('closeTabs');
  assert.deepEqual(cancel.ids, [right.id]);
  assert.deepEqual(cancel.closeGroups, [1]);
  h.result(cancel, undefined, false);
  assert.equal(await h.message(), false);
  close(0);
  const request = await h.next('closeTabs');
  assert.deepEqual(request.ids, [left.id, other.id]);
  assert.deepEqual(request.closeGroups, [0]);
  assert.equal(request.preserveFocus, true);
  tabs(0, [right], [0, 0]);
  h.result(request);
  assert.equal(await h.message(), true);
  assert.deepEqual(await live(), {
    groups: [[1, true, right.title, [right.title]]], visible: [[1, right.title]], active: right.title,
  });
  assert.deepEqual((await changes()).changes, [['changed', 1], ['closed', 2], ['column', 1]]);
  await h.stop();
});

test('Decorations stay scoped to the visible editor across group focus changes', async t => {
  const { h, left, right, tabs, document } = await setup(t);
  tabs(1, [left, right], [0, 0], [1, 1]);
  document(left, false);
  document(right, true);
  const next = async () => (await h.next('decorations')).update;
  h.command('tabs.paint');
  assert.equal((await next()).kind, 'register');
  assert.deepEqual([(await next()).path, (await next()).path], [left.path, right.path]);
  tabs(0, [left, right], [0, 0], [1, 1]);
  tabs(0, [right], [0, 0]);
  assert.deepEqual(await next(), { kind: 'clear', path: left.path });
  tabs(-1, [], [-1]);
  assert.deepEqual(await next(), { kind: 'clear', path: right.path });
  await h.stop();
});

test('Preview requests reach the active editor and the resulting preview state is visible to extensions', async t => {
  const { h, left, tabs, document } = await setup(t);
  writeFileSync(left.path, 'text');
  tabs(0, [left], [0, 0]);
  document(left, true);
  for (const [preview, command] of [[true], [false], [true, 'vscode.open'], [false, 'vscode.openWith']]) {
    h.send({ type: 'command', id: 'tabs.show', args: [left.title, null, true, preview, command] });
    const request = await h.next('open');
    assert.equal(request.path, left.path);
    assert.equal(request.preview, preview);
    assert.equal(request.preserveFocus, true);
    h.send({ type: 'tabs', active: 0, tabs: [left], groups: [
      { id: 1, indices: [0], active: 0, preview: preview ? 0 : undefined },
    ] });
    h.result(request);
    assert.deepEqual(await h.message(), command ?? [1, 1]);
    h.command('tabs.pins');
    assert.deepEqual(await h.message(), [[[1, false, preview]]]);
  }
  await h.stop();
});

test('showTextDocument honors explicit group placement and preserves focus when requested', async t => {
  const { h, left, right, tabs, document } = await setup(t);
  tabs(0, [left, right], [0, 0, 1]);
  document(left, true);
  document(right, false);
  const show = (column, preserve) => h.send({ type: 'command', id: 'tabs.show', args: [right.title, column, preserve] });
  for (const [column, expected] of [[-2, -2], [2, 1]]) {
    show(column, true);
    const request = await h.next('open');
    assert.equal(request.path, right.path);
    assert.equal(request.column, expected);
    assert.equal(request.preserveFocus, true);
    tabs(0, [left, right], [0, 0], [1, 1]);
    h.result(request);
    assert.deepEqual(await h.message(), [2, 1]);
  }
  show(1, false);
  const request = await h.next('open');
  assert.equal(request.column, 0);
  assert.equal(request.preserveFocus, false);
  tabs(1, [left, right], [1, 0, 1]);
  h.result(request);
  assert.deepEqual(await h.message(), [1, 1]);
  await h.stop();
});

test('Loading a URI before showing it beside the active group does not steal focus', async t => {
  const { h, left, tabs, document, live } = await setup(t);
  const right = { id: 'cargo', kind: 'text', title: 'Cargo.toml', path: resolve(left.path, '../Cargo.toml') };
  tabs(0, [left], [0, 0]);
  document(left, true);
  h.command('test.showBeside');
  const preload = await h.next('open');
  assert.equal(preload.path, right.path);
  assert.equal(preload.background, true);
  assert.equal(preload.column, undefined);
  assert.equal(preload.preserveFocus, undefined);
  tabs(0, [left, right], [0, 0, 1]);
  document(right, false);
  h.result(preload);
  const request = await h.next('open');
  assert.equal(request.column, -2);
  assert.equal(request.preserveFocus, true);
  assert.equal(request.background, undefined);
  tabs(0, [left, right], [0, 0], [1, 1]);
  h.result(request);
  assert.equal((await h.next('message')).text, 'Opened beside ' + right.path);
  assert.equal((await live()).active, left.title);
  await h.stop();
});

test('A virtual diff and file editor remain visible together when focus moves between groups', async t => {
  const { h, left, tabs, document, live } = await setup(t, resolve('test/diff-fixture'));
  document(left, true);
  h.send({ type: 'command', id: 'test.diff', args: [null, null, false, -2] });
  const request = await h.next('diff');
  assert.equal(request.column, -2);
  const { original, modified, title } = request;
  const diff = { id: 'review', kind: 'diff', original, modified, title };
  tabs(1, [left, diff], [0, 0], [1, 1]);
  h.send({ type: 'blur' });
  h.result(request);
  const visible = [[1, left.title], [2, 'sample.js']];
  assert.deepEqual((await live()).visible, visible);
  tabs(0, [left, diff], [0, 0], [1, 1]);
  document(left, true);
  const state = await live();
  assert.deepEqual(state.visible, visible);
  assert.equal(state.active, left.title);
  await h.stop();
});

test('three visible editors, explicit third column and closing an interior group', async t => {
  const { h, left, right, other, tabs, document, live } = await setup(t);
  tabs(2, [left, right, other], [0, 0], [1, 1], [2, 2]);
  document(left, false);
  document(right, false);
  document(other, true);
  assert.deepEqual(await live(), {
    groups: [[1, false, left.title, [left.title]], [2, false, right.title, [right.title]], [3, true, other.title, [other.title]]],
    visible: [[1, left.title], [2, right.title], [3, other.title]], active: other.title,
  });
  h.send({ type: 'command', id: 'tabs.show', args: [other.title, 3, true] });
  const req = await h.next('open');
  assert.equal(req.column, 2);
  h.result(req);
  assert.deepEqual(await h.message(), [3, 3]);
  tabs(1, [left, other], [0, 0], [1, 1]);
  assert.deepEqual((await live()).visible, [[1, left.title], [2, other.title]]);
  await h.stop();
});

test('sparse columns preserve actual editor positions and close empty groups via native layout', async t => {
  const { h, left, right, tabs, document, live } = await setup(t);
  tabs(0, [left, right], [0, 0, 1]);
  document(left, true);
  document(right, false);
  h.send({ type: 'command', id: 'tabs.show', args: [right.title, 9, true] });
  const req = await h.next('open');
  assert.equal(req.column, 8);
  tabs(0, [left, right], [0, 0], ...Array(7).fill([-1]), [1, 1]);
  h.result(req);
  assert.deepEqual(await h.message(), [9, 1]);
  const state = await live();
  assert.equal(state.groups.length, 9);
  assert.deepEqual(state.groups[4], [5, false, null, []]);
  assert.deepEqual(state.visible, [[1, left.title], [9, right.title]]);
  h.send({ type: 'command', id: 'tabs.closeGroup', args: [4] });
  const close = await h.next('closeTabs');
  assert.deepEqual(close.closeGroups, [4]);
  assert.deepEqual(close.ids, []);
  tabs(0, [left, right], [0, 0], ...Array(6).fill([-1]), [1, 1]);
  h.result(close);
  assert.equal(await h.message(), true);
  assert.deepEqual((await live()).visible, [[1, left.title], [8, right.title]]);
  await h.stop();
});
