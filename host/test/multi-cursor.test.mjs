import assert from 'node:assert/strict';
import test from 'node:test';
import { resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const pos = (line, character) => ({ line, character });
const selections = [[1, 3, 1, 0], [0, 0, 0, 3], [0, 6, 0, 4]];

async function setup(t, ...extra) {
  const p = project(t);
  const h = await launch(t, p, resolve('test/multi-cursor-fixture'), ...extra);
  await h.next('menus');
  const doc = { type: 'document', path: p.path, text: 'red 😀\r\nred', version: 14,
    anchor: pos(1, 3), activePosition: pos(1, 0), active: true, languageId: 'plaintext' };
  return { h, doc, inspect: async () => { h.command('test.inspectCursors'); return h.message(); } };
}

async function events(h) {
  h.command('test.selectionEvents');
  return h.message();
}

function runCursor(h, ...args) {
  h.send({ type: 'command', id: 'test.cursorCommands', args });
}

test('extensions discover core cursor commands and forward only their supported arguments', async t => {
  const { h, doc } = await setup(t);
  runCursor(h);
  const ids = new Set(await h.message());
  assert.ok(ids.has('cursorMove'));
  runCursor(h, 'cursorHome'); // no active editor
  assert.deepEqual(await h.message(), { ok: true });
  h.send(doc);
  const options = { pageSize: 8, sticky: false, value: 7, to: 'up', select: true };
  for (const name of ['Left', 'Right', 'Up', 'Down', 'PageUp', 'PageDown', 'Home', 'End', 'LineStart', 'LineEnd', 'Top', 'Bottom']) {
    for (const suffix of ['', 'Select']) {
      const command = 'cursor' + name + suffix;
      assert.ok(ids.has(command), command);
      runCursor(h, command, options);
      const { requestId, ...event } = await h.next('editorCommand');
      const expected = { type: 'editorCommand', path: doc.path, version: doc.version, command };
      if (name.startsWith('Page')) expected.args = { pageSize: 8 };
      if (name === 'End') expected.args = { sticky: false };
      assert.deepEqual(event, expected);
      h.result({ requestId });
      assert.deepEqual(await h.message(), { ok: true });
    }
  }
  await h.stop();
});

test('extensions discover and execute all word motions, accessibility commands and legacy aliases', async t => {
  const { h, doc } = await setup(t);
  const names = ['', 'Start', 'End', 'Part', 'Accessibility'].flatMap(kind => [kind + 'Left', kind + 'Right']);
  const commands = [...names, 'PartStartLeft'].flatMap(name => ['cursorWord' + name, 'cursorWord' + name + 'Select']);
  runCursor(h);
  assert.deepEqual((await h.message()).filter(id => id.startsWith('cursorWord')).sort(), commands.sort());
  h.send({ ...doc, tabId: 'words' });
  for (const command of commands) {
    runCursor(h, command, { to: 'down', select: true, sticky: true, wordSeparators: '!' });
    const { requestId, ...event } = await h.next('editorCommand');
    assert.deepEqual(event, { type: 'editorCommand', path: doc.path, version: doc.version, tabId: 'words', command });
    h.result({ requestId });
    assert.deepEqual(await h.message(), { ok: true });
  }
  await h.stop();
});

test('cursorMove honors defaults and rejects invalid arguments without dispatching editor actions', async t => {
  const { h, doc } = await setup(t);
  h.send({ ...doc, tabId: 'single' });
  for (const [command, input, args] of [
    ['cursorMove', { to: 'left', value: 0, by: 'constructor', extra: 1 }, { to: 'left' }],
    ['cursorMove', { to: 'wrappedLineColumnCenter', source: 'mouse', constructor: 'ignored' }, { to: 'wrappedLineColumnCenter' }],
    ['cursorMove', { to: 'viewPortIfOutside', select: false }, { to: 'viewPortIfOutside', select: false }],
    ['cursorPageUp', { pageSize: 0 }, undefined],
    ['cursorEnd', { sticky: true }, { sticky: true }],
  ]) {
    runCursor(h, command, input);
    const event = await h.next('editorCommand');
    assert.equal(event.tabId, 'single');
    assert.deepEqual(event.args, args);
    h.result(event);
    assert.deepEqual(await h.message(), { ok: true });
  }
  for (const args of [[], [{ to: 'wrong' }], [{ to: 'constructor' }]]) {
    runCursor(h, 'cursorMove', ...args);
    assert.deepEqual(await h.message(), { ok: true });
  }
  for (const arg of [null, 'left', [], {}, { to: 1 }, { to: 'left', value: -1 }, { to: 'up', value: 2 ** 31 },
    { to: 'right', select: 1 }, { to: 'right', by: {} }, { to: 'right', noHistory: 'yes' }]) {
    runCursor(h, 'cursorMove', arg);
    assert.match((await h.message()).error, /Invalid cursorMove/);
  }
  runCursor(h, 'cursorPageDown', { pageSize: 1.5 });
  assert.match((await h.message()).error, /Invalid cursorPageDown/);
  runCursor(h, 'cursorEndSelect', { sticky: 1 });
  assert.match((await h.message()).error, /Invalid cursorEndSelect/);
  assert.ok(!h.pendingTypes().includes('editorCommand'));
  await h.stop();
});

test('cursorMove targets the active split and resolves after the native multi-selection update', async t => {
  const { h, doc } = await setup(t);
  await events(h);
  const tabs = ['first', 'second'].map(id => ({ id, kind: 'text', title: 'test.js', path: doc.path }));
  const layout = { type: 'tabs', tabs, groups: tabs.map((_, i) => ({ id: i + 1, active: i, indices: [i] })) };
  h.send({ ...layout, active: 1 });
  h.send({ ...doc, tabId: 'second' });
  h.send({ ...doc, tabId: 'first', active: false, version: 15 });
  const args = { to: 'up', by: 'foldedLine', value: 2, select: true, noHistory: true };
  h.send({ type: 'command', id: 'test.inspectCursors', args: ['cursorMove', { ...args, sticky: true }] });
  const { requestId, ...action } = await h.next('editorCommand');
  assert.deepEqual(action, { type: 'editorCommand', path: doc.path, version: 15, tabId: 'second', command: 'cursorMove', args });
  h.send({ type: 'selection', path: doc.path, tabId: 'second', version: 15, anchor: pos(0, 6), activePosition: pos(0, 4),
    secondary: [[pos(0, 0), pos(0, 3)]], selectionSource: 'command' });
  h.result({ requestId });
  assert.deepEqual((await h.message()).selected, ['😀', 'red']);
  assert.deepEqual((await events(h)).at(-1), [2, 15, 'Command', [[0, 6, 0, 4], [0, 0, 0, 3]]]);
  h.send({ ...layout, active: 0 });
  runCursor(h, 'cursorLineStart');
  const first = await h.next('editorCommand');
  assert.equal(first.tabId, 'first');
  h.result(first);
  assert.deepEqual(await h.message(), { ok: true });
  await h.stop();
});

test('read-only virtual documents accept cursor commands with the current URI, model and version', async t => {
  const { h } = await setup(t, resolve('test/virtual-fixture'));
  h.command('test.virtual');
  const open = await h.next('virtualDocument');
  const { uri, model, version } = open;
  h.send({ type: 'tabs', active: 0, tabs: [{ id: 'snapshot', kind: 'virtual', uri, title: 'notes.txt' }] });
  h.result(open);
  await h.message();
  h.send({ type: 'command', id: 'test.inspectCursors', args: ['cursorDownSelect'] });
  const { requestId, ...action } = await h.next('editorCommand');
  assert.deepEqual(action, { type: 'editorCommand', uri, model, version, command: 'cursorDownSelect' });
  h.send({ type: 'virtualSelection', uri, model, version, anchor: pos(0, 10), activePosition: pos(1, 8), selectionSource: 'command' });
  h.result({ requestId });
  assert.deepEqual((await h.message()).selected, ['😀\nOriginal']);
  h.send({ type: 'command', id: 'test.inspectCursors', args: ['cursorWordAccessibilityLeftSelect'] });
  const { requestId: wordRequest, ...word } = await h.next('editorCommand');
  assert.deepEqual(word, { type: 'editorCommand', uri, model, version, command: 'cursorWordAccessibilityLeftSelect' });
  h.send({ type: 'virtualSelection', uri, model, version, anchor: pos(0, 10), activePosition: pos(1, 0), selectionSource: 'command' });
  h.result({ requestId: wordRequest });
  assert.deepEqual((await h.message()).selected, ['😀\n']);
  await h.stop();
});

test('selection kinds reflect the native source, including command echoes and secondary-only changes', async t => {
  const { h, doc } = await setup(t);
  assert.deepEqual(await events(h), []);
  h.send({ ...doc, selectionSource: 'mouse' });
  h.command('test.selectCursors');
  const setter = await h.next('selection');
  assert.deepEqual(await events(h), []); // no event until native confirmation
  h.send({ ...setter, selectionSource: 'command' });
  h.send({ ...setter, selectionSource: 'keyboard' }); // same positions
  h.send({ ...setter, secondary: [], selectionSource: 'mouse' });
  h.send({ ...doc, version: 15, anchor: pos(0, 0), activePosition: pos(0, 1), selectionSource: 'keyboard' });
  h.send({ ...doc, version: 16 });
  h.send({ ...setter, version: 16, selectionSource: 'unknown' });
  assert.deepEqual(await events(h), [
    [1, 14, 'Command', selections],
    [1, 14, 'Mouse', selections.slice(0, 1)],
    [1, 15, 'Keyboard', [[0, 0, 0, 1]]],
    [1, 16, null, selections.slice(0, 1)],
    [1, 16, null, selections],
  ]);
  await h.stop();
});

test('split editor selection events retain the initiating pane and source across model updates', async t => {
  const { h, doc } = await setup(t);
  await events(h);
  const tabs = ['first', 'second'].map(id => ({ id, kind: 'text', title: 'test.js', path: doc.path }));
  h.send({ type: 'tabs', active: 0, tabs, groups: tabs.map((_, i) => ({ id: i + 1, active: i, indices: [i] })) });
  h.send({ ...doc, tabId: 'first' });
  const select = { type: 'selection', path: doc.path, version: doc.version, anchor: pos(0, 0), activePosition: pos(0, 2) };
  h.send({ ...select, tabId: 'second', selectionSource: 'mouse' });
  h.send({ ...select, tabId: 'first', selectionSource: 'keyboard' });
  h.send({ ...doc, tabId: 'second', active: false, version: 15, text: 'RED 😀\r\nred', selectionSource: 'command' });
  h.send({ ...select, tabId: 'second', selectionSource: 'mouse' }); // stale version
  assert.deepEqual(await events(h), [
    [2, 14, 'Mouse', [[0, 0, 0, 2]]],
    [1, 14, 'Keyboard', [[0, 0, 0, 2]]],
    [2, 15, 'Command', selections.slice(0, 1)],
  ]);
  await h.stop();
});

test('provider selections use their own source and reject stale versions and model IDs', async t => {
  const { h } = await setup(t, resolve('test/virtual-fixture'));
  await events(h);
  h.command('test.openScratch');
  const open = await h.next('virtualDocument');
  const { uri, model } = open;
  h.send({ type: 'tabs', active: 0, tabs: [{ id: 'scratch', kind: 'virtual', title: 'Scratch', uri }] });
  h.result(open);
  const select = { type: 'virtualSelection', uri, model, version: 1, anchor: pos(0, 0), activePosition: pos(0, 1) };
  h.send({ ...select, selectionSource: 'keyboard' });
  h.send({ type: 'virtualChanged', uri, model, version: 2, text: 'red 😀\nred', dirty: true });
  h.send({ ...select, activePosition: pos(0, 2), selectionSource: 'keyboard' });
  h.send({ ...select, model: model + 1, version: 2, activePosition: pos(0, 2), selectionSource: 'keyboard' });
  h.send({ ...select, version: 2, activePosition: pos(0, 3), selectionSource: 'mouse' });
  h.command('test.selectCursors');
  const setter = await h.next('virtualSelection');
  assert.equal(setter.version, 2);
  h.send({ ...setter, selectionSource: 'command' });
  assert.deepEqual(await events(h), [
    [1, 1, 'Keyboard', [[0, 0, 0, 1]]],
    [1, 2, 'Mouse', [[0, 0, 0, 3]]],
    [1, 2, 'Command', selections],
  ]);
  await h.stop();
});

test('extension selections and native selection-only changes round-trip all active ends', async t => {
  const { h, doc, inspect } = await setup(t);
  h.send(doc);
  const menus = await h.next('menus');
  assert.equal(menus.palette['test.inspectCursors'], 0xffff0000);
  h.command('test.selectCursors');
  const event = await h.next('selection');
  assert.deepEqual(event, {
    type: 'selection', path: doc.path, version: 14, anchor: doc.anchor, activePosition: doc.activePosition,
    secondary: [[pos(0, 0), pos(0, 3)], [pos(0, 6), pos(0, 4)]],
  });
  h.send(event);
  h.send(event);
  h.send({ ...event, version: 13, secondary: [] });
  assert.deepEqual(await inspect(), { cursors: selections, count: 1, last: selections, selected: ['red', 'red', '😀'] });
  h.send({ ...event, secondary: event.secondary.slice(0, 1) });
  assert.deepEqual((await inspect()).cursors, selections.slice(0, 2));
  h.send({ ...doc, version: 15 });
  const result = await inspect();
  assert.equal(result.count, 3);
  assert.deepEqual(result.cursors, selections.slice(0, 1));
  await h.stop();
});

test('document snapshots preserve multiple selections and awaited commands see native replies', async t => {
  const { h, doc, inspect } = await setup(t);
  h.send({ ...doc, secondary: [[pos(0, 0), pos(0, 3)], [pos(0, 6), pos(0, 4)]] });
  assert.deepEqual((await inspect()).cursors, selections);
  h.send({ type: 'command', id: 'test.inspectCursors', args: ['removeSecondaryCursors'] });
  const action = await h.next('multiCursor');
  assert.equal(action.path, doc.path);
  assert.equal(action.command, 'removeSecondaryCursors');
  assert.equal(action.version, doc.version);
  h.send({ ...doc, type: 'selection', secondary: [] });
  h.result(action);
  assert.deepEqual((await h.message()).cursors, selections.slice(0, 1));
  await h.stop();
});

test('native line commands publish edited documents before resolving executeCommand', async t => {
  const { h, doc } = await setup(t);
  const secondary = [[pos(0, 0), pos(0, 3)], [pos(0, 6), pos(0, 4)]];
  h.send({ ...doc, secondary });
  const command = 'editor.action.transformToUppercase';
  h.send({ type: 'command', id: 'test.inspectCursors', args: [command] });
  const action = await h.next('editorCommand');
  assert.equal(action.path, doc.path);
  assert.equal(action.command, command);
  assert.equal(action.version, doc.version);
  h.send({ ...doc, version: 15, secondary, text: 'RED 😀\r\nRED' });
  h.result(action);
  const result = await h.message();
  assert.deepEqual(result.cursors, selections);
  assert.deepEqual(result.selected, ['RED', 'RED', '😀']);
  h.send({ type: 'command', id: 'test.inspectCursors',
    args: ['editor.action.trimTrailingWhitespace', { reason: 'auto-save' }] });
  const trim = await h.next('editorCommand');
  assert.equal(trim.autoSave, true);
  assert.equal(trim.version, 15);
  h.result(trim);
  assert.deepEqual((await h.message()).cursors, selections);
  await h.stop();
});
