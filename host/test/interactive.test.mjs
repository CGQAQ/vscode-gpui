import assert from 'node:assert/strict';
import test from 'node:test';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { launch, project, suggestions } from './helpers.mjs';

const NOTEBOOK = 'untitled:/Interactive-1.interactive';
const INPUT = 'vscode-interactive-input:/InteractiveInput-1';

async function setup(t, settings, p = project(t)) {
  if (settings) {
    mkdirSync(join(p.dir, 'state'), { recursive: true });
    writeFileSync(join(p.dir, 'state', 'settings.json'), JSON.stringify(settings));
  }
  const h = await launch(t, p, '../examples/notebook-extension', 'test/interactive-fixture');
  const run = (...args) => h.send({ type: 'command', id: 'test.interactive', args });
  let book;
  const tabs = cell => h.send({ type: 'tabs', active: 0, groups: [{ id: 1, active: 0, indices: [0] }], tabs: [{ id: 'notebook:' + book.id, notebookId: book.id,
    kind: 'notebook', title: book.title, uri: book.untitledUri, inputUri: book.input.uri, viewType: book.viewType, cell }] });
  async function open(...args) {
    run('open', ...args);
    const shown = await h.next('notebook');
    book = shown.event;
    tabs(book.input.uri);
    h.result(shown);
    return book;
  }
  /** Open a window of the last time, as the editor does when it starts. */
  async function reopen(path) {
    h.send({ type: 'notebook', op: 'open', path, page: true });
    ({ event: book } = await h.next('notebook'));
    tabs(book.input.uri);
    return book;
  }
  const state = async () => {
    run('state');
    return h.message();
  };
  const send = (op, fields) => h.send({ type: 'notebook', op, id: book.id, ...fields });
  /** Give the notebook another cell, as the editor does for code from the box. */
  function add(handle, text) {
    book.order = [...book.order ?? [], handle];
    send('arrange', { order: book.order, cells: [{ handle, language: 'javascript', markup: false, text }] });
    send('run', { handles: [handle] });
  }
  async function output(handle) {
    for (;;) {
      const { event } = await h.next('notebook');
      if (event.op === 'output' && event.handle === handle && !event.running && event.success != null) return event;
    }
  }
  return { p, h, run, open, reopen, tabs, state, send, add, output };
}

test('an extension opens an interactive window with a kernel, a place and a name', async t => {
  const { h, open, run, state, send } = await setup(t);
  const book = await open({ viewColumn: 0, preserveFocus: true }, 'other', 'Numbers');
  assert.deepEqual([book.untitledUri, book.viewType, book.title], [NOTEBOOK, 'interactive', 'Numbers']);
  assert.deepEqual([book.input.scratch, book.dirty, book.column, book.preserveFocus], [true, false, 0, true]);
  assert.deepEqual(book.cells, []);
  assert.equal(book.kernel.label, 'Kernel other');
  assert.deepEqual([book.input.uri, book.input.language, book.input.text], [INPUT, 'json', '']);
  assert.deepEqual(await h.message(), { notebook: NOTEBOOK, input: INPUT, type: 'interactive', column: 1 });
  const { seen, tab, title, language, dirty, untitled, active, visible } = await state();
  // A text opens again with its language, as in VS Code.
  assert.deepEqual([...new Set(seen.filter(line => line.startsWith('open')))], ['open ' + INPUT, 'open ' + NOTEBOOK]);
  assert.deepEqual(tab, ['InteractiveWindowInput', NOTEBOOK, INPUT]);
  assert.deepEqual([title, language, dirty, untitled], ['Numbers', 'json', false, true]);
  assert.equal(active, INPUT);
  assert.deepEqual(visible, [INPUT]);

  // Its address shows it again.
  run('show', { preserveFocus: false });
  const again = await h.next('notebook');
  assert.deepEqual([again.event.op, again.event.id], ['reveal', book.id]);
  h.result(again);
  assert.equal((await h.message()).notebook, NOTEBOOK);

  // Others get the next numbers, also at the same time. Either can be first.
  run('open', 0);
  run('open', 0);
  const others = [];
  while (others.length < 2) {
    const other = await h.next('notebook');
    others.push([other.event.untitledUri, other.event.title]);
    h.result(other, null, false);
    await h.next('error');
  }
  assert.deepEqual(others.sort(), [2, 3].map(number => [`untitled:/Interactive-${number}.interactive`, 'Interactive-' + number]));

  send('close');
  const { seen: rest } = await state();
  assert.ok(rest.includes('close ' + INPUT) && rest.includes('close ' + NOTEBOOK));
  await h.stop(/Error: Could not show notebook editor/g);
});

test('code from the box runs below the cells before it, also while one of them runs', async t => {
  const { h, open, run, state, add, output, send } = await setup(t);
  const { input } = await open(undefined, 'adder');
  await h.message();
  send('text', { handle: input.handle, text: '1+2', version: 2 });
  let now = await state();
  assert.deepEqual([now.text, now.dirty, now.language, now.cells], ['1+2', false, 'javascript', []]);
  assert.ok(now.seen.includes('input 1+2'));
  add(0, '1+2');
  const first = await output(0);
  assert.deepEqual([first.success, first.order], [true, 1]);
  assert.match(first.output, /sum 3/);
  add(1, 'wait');
  add(2, '4');
  assert.match((await output(2)).output, /sum 4/);
  // The extension adds cells of its own meanwhile.
  run('add', '5');
  const edit = await h.next('notebookEdits');
  assert.deepEqual(edit.edits[0].before, [0, 1, 2]);
  assert.equal(edit.edits[0].splices[0].index, 3);
  h.result(edit, [3]);
  assert.equal(await h.message(), true);
  run('release');
  assert.match((await output(1)).output, /waited/);
  now = await state();
  assert.deepEqual([now.cells, now.dirty], [['1+2', 'wait', '4', '5'], false]);
  add(4, 'words');
  assert.equal((await output(4)).success, false);
  await h.stop();
});

test('a window in two editors is one window, which shows where the user was', async t => {
  const { h, open, run, state, send } = await setup(t);
  const { id, title, untitledUri: uri, input } = await open(undefined, 'adder');
  await h.message();
  const views = [id, id + ':1'];
  send('editor', { view: views[1], selections: [], like: id });
  h.send({ type: 'tabs', active: 1, groups: views.map((_, i) => ({ id: i + 1, active: i, indices: [i] })),
    tabs: views.map(view => ({ id: 'notebook:' + view, notebookId: id, view, kind: 'notebook', title, uri, inputUri: input.uri,
      viewType: 'interactive', cell: input.uri })) });
  send('text', { handle: input.handle, text: '1+2', version: 2 });
  const now = await state();
  assert.deepEqual([now.text, now.visible, now.active], ['1+2', [INPUT, INPUT], INPUT]);
  assert.deepEqual(now.tab, ['InteractiveWindowInput', NOTEBOOK, INPUT]);
  for (const [i, view] of views.entries()) {
    run('show', { preserveFocus: false });
    const shown = await h.next('notebook');
    assert.deepEqual([shown.event.op, shown.event.id], ['reveal', id]);
    h.result(shown, { view });
    assert.equal((await h.message()).column, i + 1);
  }
  // The other editor still has the window.
  send('editorGone', { view: id });
  assert.equal((await state()).seen.some(line => line.startsWith('close')), false);
  await h.stop();
});

test('languages, edits and menus work in the box', async t => {
  const { h, open, run, state, send, add, output } = await setup(t);
  const { input, id } = await open(undefined, 'adder');
  await h.message();
  run('type', '7+8');
  const edit = await h.next('edit');
  assert.deepEqual([edit.path, edit.version, edit.text], [INPUT, 1, '7+8']);
  send('text', { handle: input.handle, text: '7+8', version: 2 });
  h.result(edit);
  assert.equal(await h.message(), true);
  const at = { line: 0, character: 0 };
  const found = await suggestions(h).suggest({ path: INPUT, version: 2, text: '7+8', anchor: at, activePosition: at });
  assert.deepEqual(found.map(item => item.label), ['40+2', '4000+2']);
  add(0, '7+8');
  await output(0);
  let menus;
  do { menus = await h.next('menus'); } while (!menus.notebook?.cells?.rows.length);
  assert.equal(menus.notebook.id, id);
  assert.deepEqual(menus.notebook.items.map(item => item.id), ['test.interactiveBar']);
  assert.deepEqual(menus.notebook.cells.tables.flat().map(item => item.id), ['test.interactiveCell']);
  // The box follows the kernel.
  run('kernel');
  assert.deepEqual((({ path, languageId }) => ({ path, languageId }))(await h.next('mode')), { path: INPUT, languageId: 'json' });
  assert.equal((await state()).language, 'json');
  await h.stop();
});

test('a window comes back after a restart with its cells, its text and its kernel', async t => {
  const first = await setup(t);
  const { input, input: { backup } } = await first.open(undefined, 'adder', 'Sums');
  await first.h.message();
  first.add(0, '20+3');
  await first.output(0);
  // What is typed just before the end is there too.
  first.send('text', { handle: input.handle, text: 'half a th', version: 2 });
  await first.state();
  await first.h.stop();
  assert.equal(JSON.parse(readFileSync(backup)).text, 'half a th');

  const { h, reopen, run, state, add, output, send } = await setup(t, undefined, first.p);
  const book = await reopen(backup);
  assert.deepEqual([book.title, book.untitledUri, book.page, book.input.scratch, book.input.backup], ['Sums', NOTEBOOK, true, true, backup]);
  assert.deepEqual([book.input.uri, book.input.text], [INPUT, 'half a th']);
  const [cell] = book.cells;
  assert.deepEqual([cell.text, cell.language, cell.order], ['20+3', 'javascript', 1]);
  assert.match(cell.output, /sum 23/);
  const now = await state();
  assert.deepEqual([now.cells, now.text, now.dirty, now.language], [['20+3'], 'half a th', false, 'javascript']);
  // The same kernel runs the next code without a question.
  book.order = [0];
  add(1, '5+5');
  assert.match((await output(1)).output, /sum 10/);
  // A new window doesn't take its place.
  run('open', 0, 'adder');
  const other = await h.next('notebook');
  assert.equal(other.event.untitledUri, 'untitled:/Interactive-2.interactive');
  h.result(other);
  await h.message();
  // A window that the user closes stays away.
  send('close');
  await state();
  await h.stop();
  assert.deepEqual([existsSync(backup), existsSync(other.event.input.backup)], [false, true]);
});

test('outputs over the limit are not there after a restart', async t => {
  const first = await setup(t, { 'notebook.backup.sizeLimit': 0.001 });
  const { input: { backup } } = await first.open(undefined, 'adder', 'Sums');
  await first.h.message();
  first.add(0, '20+3');
  await first.output(0);
  await first.state();
  await first.h.stop();
  const { h, reopen } = await setup(t, undefined, first.p);
  const { cells: [cell] } = await reopen(backup);
  assert.deepEqual([cell.text, cell.order, cell.output ?? ''], ['20+3', 1, '']);
  await h.stop();
});

test('a window can ask before it closes, and becomes a notebook in a file', async t => {
  const { p, h, open, state, add, output, send } = await setup(t, { 'interactiveWindow.promptToSaveOnClose': true });
  const book = await open(undefined, 'adder', 'Sums');
  assert.equal(book.input.scratch, false);
  await h.message();
  add(0, '1+1');
  await output(0);
  assert.equal((await state()).dirty, true);
  const wrong = join(p.root, 'sums.nothing');
  send('saveAs', { path: wrong, cell: 0 });
  let failed;
  do { failed = (await h.next('notebook')).event; } while (failed.op !== 'failed');
  assert.match(failed.message, /No notebook type matches sums.nothing/);
  const path = join(p.root, 'sums.gpnb');
  send('saveAs', { path, cell: 0 });
  let saved;
  do { saved = (await h.next('notebook')).event; } while (saved.op !== 'opened');
  assert.deepEqual([saved.path, saved.viewType, saved.source.id, saved.source.unchanged, saved.input],
    [path, 'gpui.text-notebook', book.id, true, undefined]);
  assert.ok(existsSync(path));
  assert.equal(JSON.parse(readFileSync(path)).cells[0].text, '1+1');
  await h.stop();
});
