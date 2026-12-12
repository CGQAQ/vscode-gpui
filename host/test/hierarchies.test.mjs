import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function setup(t, config) {
  const p = project(t);
  if (config) {
    mkdirSync(resolve(p.root, '.vscode'));
    writeFileSync(resolve(p.root, '.vscode/settings.json'), JSON.stringify(config));
  }
  const h = await launch(t, p, resolve('test/hierarchy-fixture'));
  const doc = {
    type: 'document', active: true, dirty: true, text: '😀 demo() {\r\n  root();\r\n}',
    path: p.path, languageId: 'javascript', version: 1, activePosition: { line: 0, character: 3 },
  };
  h.send(doc);
  const other = {
    ...doc, path: resolve(p.root, 'other file.txt'), languageId: 'plaintext', explicitLanguage: true,
  };
  return { h, doc, other };
}

test('public hierarchy commands preserve item identity, edges, multiple roots and UTF-16 ranges', async t => {
  const { h } = await setup(t);
  h.command('hierarchy.roundTrip');
  assert.deepEqual(await h.message(), [
    'demo', true, true, true, true, 'javascript caller', true, true, 'javascript caller child', true,
    2, true, 'Second parent child',
  ]);
  await h.stop();
});

test('sessions from distinct providers stay independent, expire and are dropped on disposal', async t => {
  const { h, other } = await setup(t);
  h.command('hierarchy.sessions');
  const open = await h.next('open');
  assert.equal(open.path, other.path);
  assert.equal(open.background, true);
  h.send({ ...other, active: false });
  h.result(open);
  assert.deepEqual(await h.message(), ['javascript caller', 'plaintext caller', 0, 1, 0, 0]);
  await h.stop();
});

test('native call hierarchy follows an outgoing call across files', async t => {
  const { h, other } = await setup(t);
  h.command('editor.showCallHierarchy');
  const choose = await h.next('pick');
  assert.deepEqual(choose.items.map(item => item.label), ['Incoming Calls', 'Outgoing Calls']);
  h.result(choose, 1);
  const results = await h.next('pick');
  assert.equal(results.items[0].label, 'demo child');
  h.result(results, 0);
  const open = await h.next('open');
  assert.equal(open.path, other.path);
  h.send(other);
  h.result(open);
  assert.deepEqual(await h.next('selection'), {
    type: 'selection', path: other.path, anchor: { line: 0, character: 3 }, activePosition: { line: 0, character: 7 },
  });
  await h.stop();
});

test('native type hierarchy chooses one of several roots before navigating', async t => {
  const { h, doc } = await setup(t);
  h.command('editor.showTypeHierarchy');
  const roots = await h.next('pick');
  assert.deepEqual(roots.items.map(item => item.label), ['First', 'Second']);
  h.result(roots, 1);
  const choose = await h.next('pick');
  assert.deepEqual(choose.items.map(item => item.label), ['Supertypes', 'Subtypes']);
  h.result(choose, 0);
  const results = await h.next('pick');
  assert.equal(results.items[0].label, 'Second parent');
  h.result(results, 0);
  assert.equal((await h.next('selection')).path, doc.path);
  await h.stop();
});

test('folding refreshes while querying, filters invalid ranges, and falls back to indentation', async t => {
  const { h } = await setup(t);
  h.command('hierarchy.folds');
  assert.deepEqual(await h.message(), [
    [{ start: 0, end: 2, kind: 3 }, { start: 1, end: 2, kind: 1 }], [{ start: 0, end: 1 }],
  ]);
  await h.stop();
});

test('folding respects per-language region limits and disabled settings', async t => {
  const { h } = await setup(t, { '[javascript]': { 'editor.foldingMaximumRegions': 1 } });
  h.command('hierarchy.folds');
  assert.deepEqual(await h.message(), [[{ start: 0, end: 2, kind: 3 }], [{ start: 0, end: 1 }]]);
  await h.stop();
  const disabled = await setup(t, { 'editor.folding': false });
  disabled.h.command('hierarchy.folds');
  assert.deepEqual(await disabled.h.message(), [[], []]);
  await disabled.h.stop();
});

test('format-on-type and debug inline value queries preserve options and release providers', async t => {
  const { h } = await setup(t);
  h.command('hierarchy.format');
  assert.deepEqual(await h.message(), [true, 1, '   ', null, null]);
  h.command('hierarchy.values');
  assert.deepEqual(await h.message(), ['demo:43', true, 'demo', false, 'demo()', true, []]);
  await h.stop();
});

test('format on type requires the current single caret and remaps it through triggered edits', async t => {
  const { h, doc } = await setup(t, { '[javascript]': { 'editor.formatOnType': true, 'editor.tabSize': 2 } });
  const position = { line: 1, character: 9 };
  h.send({ ...doc, activePosition: position });
  h.command('hierarchy.ready');
  assert.equal(await h.message(), 'ready');
  const typed = { type: 'language', feature: 'formatOnType', path: doc.path, version: 1, position, character: ';' };
  h.send({ ...typed, character: '}' });
  assert.equal(await h.message(), 'waiting');
  h.send({ ...typed, position: doc.activePosition });
  assert.equal(await h.message(), 'cancelled');
  h.send(typed);
  const edit = await h.next('edit');
  const after = { line: 1, character: 11 };
  assert.equal(edit.text, '😀 demo() {\r\n    root();\r\n}');
  assert.deepEqual(edit.selection, { before: [position, position], after: [after, after] });
  h.result(edit);
  await h.stop();
});

test('a moved caret cancels native hierarchy navigation between picker steps', async t => {
  const { h, doc } = await setup(t);
  h.command('editor.showCallHierarchy');
  const direction = await h.next('pick');
  h.send({ type: 'selection', path: doc.path, activePosition: { line: 1, character: 0 } });
  h.result(direction, 0);
  h.command('editor.showTypeHierarchy');
  const roots = await h.next('pick');
  assert.equal(roots.title, 'Type Hierarchy');
  h.result(roots, undefined, false);
  await h.stop();
});

test('manual linked editing requires identical ranges and maps CRLF to LF offsets without changing text', async t => {
  const { h, doc } = await setup(t);
  h.command('editor.action.linkedEditing');
  assert.match((await h.next('message')).text, /No linked ranges/);
  const text = doc.text.replace('root', 'demo');
  const position = { line: 1, character: 4 };
  h.send({ ...doc, text, version: 2, activePosition: position });
  h.command('editor.action.linkedEditing');
  const edit = await h.next('edit');
  assert.equal(edit.text, text);
  assert.equal(edit.version, 2);
  assert.deepEqual(edit.selection.before, [position, position]);
  assert.deepEqual(edit.tabstops, [
    { index: 1, start: 3, end: 7 }, { index: 1, start: 14, end: 18 }, { index: 0, start: 18, end: 18 },
  ]);
  h.result(edit);
  await h.stop();
});
