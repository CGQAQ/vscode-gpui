import assert from 'node:assert/strict';
import { test } from 'node:test';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { fileUri, launch, project } from './helpers.mjs';

const fixture = resolve('test/tabs-fixture');
const uriPath = path => decodeURIComponent(pathToFileURL(path).pathname);
const scratch = { kind: 'text', title: 'Untitled-1', id: 'scratch', dirty: false };
const sync = (h, active, ...tabs) => h.send({ type: 'tabs', active, tabs });
const inspect = h => {
  h.command('tabs.inspect');
  return h.message();
};

test('Pinning preserves tab identities and updates isPinned independently of preview state', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const tabs = [scratch, { kind: 'text', title: 'test.js', path: p.path, id: 'file' }];
  sync(h, 0, ...tabs);
  const initial = await inspect(h);
  const pins = (pinned) => {
    h.send({ type: 'tabs', active: 0, tabs, groups: [{ id: 1, active: 0, indices: [1, 0], pinned }] });
    h.command('tabs.pins');
    return h.message();
  };
  const [first, second] = initial.tabs.map(([id]) => id);
  assert.deepEqual(await pins(1), [[[second, true, false], [first, false, false]]]);
  assert.equal((await inspect(h)).active, scratch.title);
  assert.deepEqual(await pins(0), [[[second, false, false], [first, false, false]]]);
  assert.deepEqual((await inspect(h)).events, [['changed', second, 'test.js']]);
});

test('a list of changes is an input with the comparisons that have two sides', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const file = fileUri(p.path);
  let listVersion = 0;
  const show = files => {
    // Only a list that is new comes with its files.
    if (files) h.send({ type: 'multiDiffList', version: ++listVersion, files });
    sync(h, 0, { kind: 'changes', title: 'Changes', id: 'list', source: 'list:/one', listVersion });
  };
  const input = async () => (await inspect(h)).tabs[0][4];
  show([['mem:/a', file], [null, 'mem:/new'], ['mem:/gone', null], ['mem:/b?1', 'mem:/b']]);
  assert.deepEqual(await input(), ['several', ['diff', 'mem:/a', file], ['diff', 'mem:/b?1', 'mem:/b']]);
  show([['mem:/a', file]]);
  const { tabs: [[id, , , , shown]], events } = await inspect(h);
  assert.deepEqual([shown, events], [['several', ['diff', 'mem:/a', file]], [['changed', id, 'Changes']]]);
  show();
  assert.deepEqual((await inspect(h)).events, []);
  show([]);
  assert.deepEqual(await input(), ['several']);
  await h.stop();
});

test('Tab events preserve API object identity across activation, edits, moves, save-as and close', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  assert.deepEqual(await inspect(h), { active: null, tabs: [], events: [] });
  const file = { kind: 'text', title: 'test.js', path: p.path, id: 'file', dirty: false };
  sync(h, 1, scratch, file);
  assert.deepEqual(await inspect(h), {
    active: file.title,
    tabs: [
      [1, scratch.title, false, false, ['text', 'untitled', scratch.title]],
      [2, file.title, true, false, ['text', 'file', uriPath(p.path)]],
    ],
    events: [['opened', 1, scratch.title], ['opened', 2, file.title]],
  });
  sync(h, 1, scratch, file);
  assert.deepEqual((await inspect(h)).events, []);
  sync(h, 0, scratch, file);
  assert.deepEqual((await inspect(h)).events, [['changed', 1, scratch.title]]);
  const dirty = { ...file, dirty: true };
  sync(h, 0, scratch, dirty);
  const edited = await inspect(h);
  assert.deepEqual(edited.events, [['changed', 2, file.title]]);
  assert.equal(edited.active, scratch.title);
  assert.equal(edited.tabs[1][3], true);
  const saved = { ...scratch, title: 'saved.ts', path: resolve(p.root, 'saved.ts') };
  sync(h, 1, dirty, saved);
  const moved = await inspect(h);
  assert.deepEqual(moved.tabs[1], [1, saved.title, true, false, ['text', 'file', uriPath(saved.path)]]);
  assert.deepEqual(moved.events, [['changed', 2, file.title], ['changed', 1, saved.title]]);
  sync(h, -1, saved);
  const blurred = await inspect(h);
  assert.equal(blurred.active, null);
  assert.deepEqual(blurred.events, [['closed', 2, file.title], ['changed', 1, saved.title]]);
  await h.stop();
});

test('Editor kinds map to upstream webview, custom, notebook, diff and unknown tab inputs', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const original = 'preview:/before?rev%3D1';
  sync(h, 0,
    { kind: 'webview', title: 'Panel', id: '1', viewType: 'myPanel' },
    { kind: 'custom', title: 'Preview', id: '2', viewType: 'custom.display', path: p.path },
    { kind: 'notebook', title: 'Book', id: '3', viewType: 'sample.book', path: p.path },
    { kind: 'diff', title: 'Compare', id: '4', original, modified: p.path },
    { kind: 'extension', title: 'Extension', id: '5' });
  assert.deepEqual((await inspect(h)).tabs.map(t => t[4]), [
    ['webview', 'mainThreadWebview-myPanel'], ['custom', 'custom.display', p.path],
    ['notebook', 'sample.book', p.path], ['diff', original, fileUri(p.path)], null,
  ]);
  await h.stop();
});

test('the tab of a merge editor has the texts of the merge', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const result = pathToFileURL(p.path).href, inGit = side => result.replace('file:', 'code-gpui-merge-' + side + ':');
  const tab = merge => ({ kind: 'text', title: 'Merging: test.js', id: 'merge', merge });
  sync(h, 0, tab([inGit('base'), inGit('right'), inGit('left'), result]));
  const [kind, ...texts] = (await inspect(h)).tabs[0][4];
  assert.equal(kind, 'merge');
  const uris = texts.map(text => new URL(text));
  assert.deepEqual(uris.map(uri => uri.protocol), ['git:', 'git:', 'git:', 'file:']);
  assert.deepEqual(uris.slice(0, 3).map(uri => JSON.parse(decodeURIComponent(uri.search.slice(1)))),
    [':1', ':3', ':2'].map(ref => ({ path: p.path, ref })));
  assert.equal(texts[3], fileUri(p.path));
  await h.stop();
});

test('tab moves resolve a stable id, wait for GPUI and report the tab that actually moved', async t => {
  const p = project(t);
  p.preload = './test/proxy-probe.mjs';
  p.env = { CODE_GPUI_TEST_PROXY: 'MainThreadEditorTabs' };
  const h = await launch(t, p, fixture);
  const move = (...args) => h.send({ type: 'command', id: 'tabs.move', args });
  const tabs = ['A', 'B', 'C'].map(id => ({ id, title: id, kind: 'text' }));
  sync(h, 1, ...tabs);
  const before = await inspect(h);
  move('A', -1, -1);
  const reorder = await h.next('moveTab');
  assert.deepEqual(reorder, { type: 'moveTab', tabId: 'A', index: -1, column: -1,
    preserveFocus: false, requestId: reorder.requestId });
  h.send({ type: 'tabs', tabs, active: 1, groups: [{ id: 1, active: 1, indices: [1, 2, 0] }], movedTab: 'A' });
  h.result(reorder);
  assert.deepEqual(await h.message(), [['B', 'C', 'A']]);
  const after = await inspect(h);
  assert.deepEqual(after.events, [['changed', before.tabs[0][0], 'A']]);
  assert.equal(after.active, 'B');
  move('C', 0, -2, true);
  const split = await h.next('moveTab');
  assert.deepEqual(split, { type: 'moveTab', tabId: 'C', index: 0, column: -2,
    preserveFocus: true, requestId: split.requestId });
  h.send({ type: 'tabs', tabs, active: 1, groups: [
    { id: 1, active: 1, indices: [1, 0] }, { id: 2, active: 2, indices: [2] },
  ] });
  h.result(split);
  assert.deepEqual(await h.message(), [['B', 'A'], ['C']]);
  move('C', 0, 0);
  h.result(await h.next('moveTab'), null, false);
  assert.match(await h.message(), /Could not move editor tab C/);
  move('missing', 0, 0);
  assert.match(await h.message(), /Unknown editor tab missing/);
  move('B', 0.5, 1);
  assert.match(await h.message(), /Invalid tab index/);
  assert.ok(!h.pendingTypes().includes('moveTab'));
  await h.stop();
});

test('Closing tabs or the editor group waits for the native decision and snapshot', async t => {
  const h = await launch(t, project(t), fixture, resolve('test/secondary-fixture'));
  const page = { kind: 'extension', title: 'Details', id: 'details' };
  sync(h, 0, scratch, page);
  h.send({ type: 'command', id: 'tabs.close', args: [[1, 0]] });
  const cancelled = await h.next('closeTabs');
  assert.deepEqual(cancelled.ids, [page.id, scratch.id]);
  assert.ok(!Object.hasOwn(cancelled, 'closeGroups'));
  assert.equal(cancelled.preserveFocus, true);
  h.result(cancelled, undefined, false);
  assert.equal(await h.message(), false);
  h.command('test.liveTabs');
  assert.equal((await h.next('message')).text, 'Live tabs [["Untitled-1",true,false],["Details",false,false]]');
  h.send({ type: 'command', id: 'test.liveTabs', args: ['closeActive'] });
  const close = await h.next('closeTabs');
  assert.deepEqual(close.ids, [scratch.id]);
  assert.ok(!Object.hasOwn(close, 'closeGroups'));
  assert.equal(close.preserveFocus, false);
  sync(h, 0, page);
  h.result(close);
  assert.equal((await h.next('message')).text, 'Tab closed true');
  h.command('tabs.close');
  const all = await h.next('closeTabs');
  assert.deepEqual(all.ids, [page.id]);
  assert.deepEqual(all.closeGroups, [0]);
  sync(h, -1);
  h.result(all);
  assert.equal(await h.message(), true);
  assert.deepEqual((await inspect(h)).tabs, []);
  await h.stop();
});

test('Text editor revealRange forwards UTF-16 coordinates and each reveal type', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  h.send({ type: 'document', path: p.path, version: 1, active: true, languageId: 'plaintext', text: '🍎a\r\nabc', dirty: false });
  for (const kind of [0, 1, 2, 3]) {
    h.send({ type: 'command', id: 'tabs.reveal', args: kind ? [kind] : [] });
    assert.deepEqual(await h.next('revealRange'), {
      type: 'revealRange', path: p.path, kind, start: { line: 0, character: 2 }, end: { line: 1, character: 3 },
    });
  }
  await h.stop();
});

test('the VS Code reopen command requests native history without replaying a stale tab id', async t => {
  const h = await launch(t, project(t), fixture);
  h.command('workbench.action.reopenClosedEditor');
  assert.deepEqual(await h.next('reopenClosedEditor'), { type: 'reopenClosedEditor' });
  await h.stop();
});

test('extension commands request the native open editor lists', async t => {
  const h = await launch(t, project(t), fixture);
  for (const command of ['showAllEditors', 'showAllEditorsByMostRecentlyUsed', 'showEditorsInActiveGroup',
    'quickOpenPreviousRecentlyUsedEditor', 'quickOpenLeastRecentlyUsedEditor',
    'quickOpenPreviousRecentlyUsedEditorInGroup', 'quickOpenLeastRecentlyUsedEditorInGroup']) {
    const id = 'workbench.action.' + command;
    h.command(id);
    assert.deepEqual(await h.next('editorPicker'), { type: 'editorPicker', id });
  }
  await h.stop();
});
