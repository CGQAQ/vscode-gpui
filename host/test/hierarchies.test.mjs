import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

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
  writeFileSync(other.path, other.text);
  h.command('hierarchy.sessions');
  assert.deepEqual(await h.message(), ['javascript caller', 'plaintext caller', 0, 1, 0, 0]);
  await h.stop();
});

function browse(h, { session, revision }, op, extra) {
  h.send({ type: 'hierarchy', session, revision, op, ...extra });
}

async function page(h) {
  const loading = await h.next('hierarchy');
  assert.equal(loading.loading, true);
  const ready = await h.next('hierarchy');
  assert.equal(ready.loading, false);
  assert.equal(ready.session, loading.session);
  assert.equal(ready.revision, loading.revision + 1);
  return ready;
}

test('call hierarchy persists across editors, switches direction, drills down and restores the previous page', async t => {
  const { h, doc, other } = await setup(t);
  h.command('editor.showCallHierarchy');
  const incoming = await page(h);
  assert.equal(incoming.calls, true);
  assert.equal(incoming.root.name, 'demo');
  assert.equal(incoming.root.path, doc.path);
  assert.equal(incoming.back, false);
  assert.equal(incoming.items[0].name, 'javascript caller');
  assert.equal(incoming.items[0].path, other.path);
  assert.deepEqual(incoming.items[0].start, { line: 0, character: 3 });
  assert.deepEqual(incoming.items[0].end, { line: 0, character: 7 });
  assert.equal(incoming.items[0]._sessionId, undefined);
  h.send(other);
  browse(h, incoming, 'direction', { reverse: true });
  const outgoing = await page(h);
  assert.equal(outgoing.reverse, true);
  assert.equal(outgoing.items[0].name, 'demo child');
  browse(h, incoming, 'drill', { index: 0 }); // stale
  browse(h, outgoing, 'drill', { index: 0 });
  const child = await page(h);
  assert.equal(child.root.name, 'demo child');
  assert.equal(child.items[0].name, 'demo child child');
  assert.equal(child.back, true);
  browse(h, child, 'back');
  const restored = await page(h);
  assert.equal(restored.root.name, 'demo');
  assert.equal(restored.reverse, true);
  browse(h, restored, 'close');
  assert.equal((await h.next('hierarchyClosed')).session, incoming.session);
  await h.stop();
});

test('direction changes cancel pending provider work without publishing a stale empty page', async t => {
  const { h, doc } = await setup(t);
  h.send({ ...doc, text: doc.text.replace('demo', 'wait'), version: 2 });
  h.command('editor.showCallHierarchy');
  const loading = await h.next('hierarchy');
  assert.equal(loading.loading, true);
  assert.equal(await h.message(), 'waiting for calls');
  browse(h, loading, 'direction', { reverse: true });
  assert.equal(await h.message(), 'cancelled calls');
  const result = await page(h);
  assert.equal(result.items[0].name, 'wait child');
  assert.equal(result.revision, loading.revision + 2);
  await h.stop();
});

test('no local root leaves no hierarchy pinned and a later valid query still succeeds', async t => {
  const { h, doc } = await setup(t);
  h.send({ type: 'selection', path: doc.path, activePosition: { line: 1, character: 0 } });
  h.command('editor.showCallHierarchy');
  assert.match((await h.next('message')).text, /No local hierarchy/);
  h.send({ type: 'selection', path: doc.path, activePosition: doc.activePosition });
  h.command('editor.showCallHierarchy');
  assert.equal((await page(h)).root.name, 'demo');
  await h.stop();
});

test('type hierarchy preserves multiple roots and navigable subtype and supertype locations', async t => {
  const { h, doc, other } = await setup(t);
  h.command('editor.showTypeHierarchy');
  const roots = await h.next('hierarchy');
  assert.equal(roots.calls, false);
  assert.deepEqual(roots.items.map(item => item.name), ['First', 'Second']);
  browse(h, roots, 'drill', { index: 1 });
  const supers = await page(h);
  assert.equal(supers.items[0].name, 'Second parent');
  assert.equal(supers.items[0].path, doc.path);
  browse(h, supers, 'direction', { reverse: true });
  const subs = await page(h);
  assert.equal(subs.items[0].name, 'Second child');
  assert.equal(subs.items[0].path, other.path);
  browse(h, subs, 'back');
  assert.deepEqual((await h.next('hierarchy')).items, roots.items);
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
  assert.equal(edit.text, '😀 demo() {\r\n    root();\r\n}');
  // The editor keeps its caret behind the typed character.
  assert.deepEqual(edit.selection, { before: [position, position] });
  assert.deepEqual(edit.spans, [{ start: 12, end: 12, length: 2 }]);
  assert.equal(edit.format, 'keep');
  h.result(edit);
  await h.stop();
});

test('a new hierarchy retires the old session and extension commands route to the native view', async t => {
  const { h } = await setup(t);
  h.command('editor.showCallHierarchy');
  const calls = await page(h);
  h.command('editor.showTypeHierarchy');
  assert.equal((await h.next('hierarchyClosed')).session, calls.session);
  const types = await h.next('hierarchy');
  browse(h, calls, 'close');
  browse(h, types, 'drill', { index: 0 });
  assert.equal((await page(h)).root.name, 'First');
  for (const id of ['editor.showSubtypes', 'editor.refocusTypeHierarchy', 'editor.closeTypeHierarchy']) {
    h.command(id);
    assert.equal((await h.next('hierarchyCommand')).id, id);
  }
  await h.stop();
});

test('names that change together are found for the current text only', async t => {
  const { h, doc, other } = await setup(t);
  assert.equal((await h.next('linkedEditingProviders')).enabled, true);
  const ask = (session, version = 1, path = doc.path) => h.send({
    type: 'linkedEditing', session, path, version, position: { line: 1, character: 4 },
  });
  const range = (line, start, end) => ({ start: { line, character: start }, end: { line, character: end } });
  const ranges = [range(1, 2, 6), range(0, 3, 7)];
  const none = session => ({ type: 'linkedEditing', session, ranges: [] });
  ask(1);
  assert.deepEqual(await h.next('linkedEditing'), { ...none(1), ranges, word: '[a-z]+' });
  ask(2, 7);
  assert.deepEqual(await h.next('linkedEditing'), none(2));
  // The last question always gets its answer.
  ask(3);
  h.send({ type: 'dismissLinkedEditing', session: 3 });
  ask(4);
  ask(5);
  let last;
  do last = await h.next('linkedEditing'); while (last.session < 5);
  assert.deepEqual(last, { ...none(5), ranges, word: '[a-z]+' });
  // Another language has no provider.
  h.send(other);
  ask(6, 1, other.path);
  assert.deepEqual(await h.next('linkedEditing'), none(6));
  await h.stop();
});

test('extensions start linked editing in the editor, also in another file', async t => {
  const { h, doc, other } = await setup(t);
  h.command('editor.action.linkedEditing');
  const start = await h.next('nativeCommand');
  assert.equal(start.id, 'editor.action.linkedEditing');
  h.result(start);
  const uri = { $mid: 1, scheme: 'file', path: decodeURIComponent(new URL(fileUri(other.path)).pathname) };
  const args = [[uri, { lineNumber: 2, column: 5 }]];
  h.send({ type: 'command', id: 'editor.action.linkedEditing', args });
  const open = await h.next('open');
  assert.equal(open.path, other.path);
  h.send({ ...doc, active: false });
  h.send(other);
  h.result(open);
  const next = await h.next('nativeCommand');
  assert.deepEqual([next.id, next.arg], ['editor.action.linkedEditing', undefined]);
  h.result(next);
  h.command('cancelLinkedEditingInput');
  assert.equal((await h.next('nativeCommand')).id, 'cancelLinkedEditingInput');
  await h.stop();
});

test('native folding uses validated exclusive GPUI boundaries and preserves language and editor identity', async t => {
  const { h, doc, other } = await setup(t);
  h.command('hierarchy.ready');
  assert.equal(await h.message(), 'ready');
  assert.equal((await h.next('refreshFolding')).enabled, true);
  const request = (session, file) => h.send({ type: 'foldingRanges', session, version: file.version, path: file.path });
  request(1, doc);
  assert.deepEqual(await h.next('foldingRanges'), {
    type: 'foldingRanges', session: 1, path: doc.path, version: 1,
    items: [{ start: 0, end: 3, kind: 'region' }, { start: 1, end: 3, kind: 'comment' }],
  });
  h.send(other);
  request(2, other);
  assert.equal((await h.next('foldingRanges')).items, null);
  request(3, { ...doc, version: 0 });
  request(4, doc);
  assert.equal((await h.next('foldingRanges')).session, 4);
  h.command('editor.foldAll');
  assert.deepEqual(await h.next('foldingCommand'), { type: 'foldingCommand', id: 'editor.foldAll' });
  const args = { levels: 2, direction: 'up', selectionLines: [3] };
  h.send({ type: 'command', id: 'editor.fold', args: [args] });
  assert.deepEqual(await h.next('foldingCommand'), { type: 'foldingCommand', id: 'editor.fold', args });
  await h.stop();
});

test('only the chosen extension tells what can be folded', async t => {
  const chosen = 'editor.defaultFoldingRangeProvider';
  for (const [config, count] of [
    // Without an answer the editor decides on its own.
    [{ [chosen]: 'other.extension' }, undefined],
    [{ [chosen]: 'other.extension', '[javascript]': { [chosen]: 'GPUI.hierarchy-test' } }, 2],
  ]) {
    const { h, doc } = await setup(t, config);
    h.command('hierarchy.ready');
    assert.equal(await h.message(), 'ready');
    h.send({ type: 'foldingRanges', session: 1, version: doc.version, path: doc.path });
    assert.equal((await h.next('foldingRanges')).items?.length, count);
    await h.stop();
  }
});

test('a replaced editor cancels a pending folding provider without returning stale candidates', async t => {
  const { h, doc } = await setup(t);
  h.send({ ...doc, text: 'waiting for folds', version: 2 });
  h.send({ type: 'foldingRanges', session: 3, path: doc.path, version: 2 });
  assert.equal(await h.message(), 'folding started');
  h.send({ ...doc, version: 3 });
  assert.equal(await h.message(), 'folding cancelled');
  h.send({ type: 'foldingRanges', session: 4, path: doc.path, version: 3 });
  assert.equal((await h.next('foldingRanges')).session, 4);
  await h.stop();
});
