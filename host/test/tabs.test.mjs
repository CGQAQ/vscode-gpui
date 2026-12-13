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
