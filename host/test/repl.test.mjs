import assert from 'node:assert/strict';
import test from 'node:test';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { launch, project } from './helpers.mjs';

const TYPE = 'gpui.text-notebook';
const URI = 'untitled:Untitled-1.gpnb?' + TYPE;

async function setup(t, settings, p = project(t)) {
  if (settings) {
    mkdirSync(join(p.dir, 'state'), { recursive: true });
    writeFileSync(join(p.dir, 'state', 'settings.json'), JSON.stringify(settings));
  }
  const h = await launch(t, p, '../examples/notebook-extension', 'test/repl-fixture');
  const run = (...args) => h.send({ type: 'command', id: 'test.repl', args });
  let book;
  const tabs = () => h.send({ type: 'tabs', active: 0, groups: [{ id: 1, active: 0, indices: [0] }], tabs: [{ id: 'notebook:' + book.id, notebookId: book.id,
    kind: 'notebook', title: book.title, path: book.path, uri: book.untitledUri, viewType: book.viewType, cell: book.input?.uri }] });
  async function open(...args) {
    run('open', ...args);
    const shown = await h.next('notebook');
    book = shown.event;
    book.order = book.cells.map(cell => cell.handle);
    tabs();
    h.result(shown);
    return book;
  }
  async function reopen(path) {
    h.send({ type: 'notebook', op: 'open', path, page: true });
    ({ event: book } = await h.next('notebook'));
    book.order = book.cells.map(cell => cell.handle);
    tabs();
    return book;
  }
  const state = async () => {
    run('state');
    return h.message();
  };
  const send = (op, fields) => h.send({ type: 'notebook', op, id: book.id, ...fields });
  const type = (text, version) => send('text', { handle: book.input.handle, text, version });
  /** Run a new cell, as the editor does for code from the box. */
  function add(handle, text) {
    book.order.push(handle);
    send('arrange', { order: book.order, cells: [{ handle, language: 'javascript', markup: false, text }] });
    send('run', { handles: [handle] });
  }
  async function output(handle) {
    for (;;) {
      const { event } = await h.next('notebook');
      if (event.op === 'output' && event.handle === handle && !event.running && event.success != null) return event;
    }
  }
  return { p, h, run, open, reopen, state, send, type, add, output };
}

test('a notebook opens as a REPL with its last cell as the box', async t => {
  const { h, open, state, type, add, output } = await setup(t);
  const book = await open('Sum REPL');
  assert.deepEqual([book.untitledUri, book.viewType, book.title, book.cells], [URI, TYPE, 'Sum REPL', []]);
  const { repl, scratch, handle, language, uri } = book.input;
  assert.deepEqual([repl, scratch, language, book.dirty, book.nextHandle], [true, true, 'python', false, 1]);
  assert.match(uri, /^vscode-notebook-cell:Untitled-1.gpnb/);
  // The box follows the kernel.
  const mode = await h.next('mode');
  assert.deepEqual([mode.path, mode.languageId], [uri, 'javascript']);
  assert.deepEqual(await h.message(), { uri: URI, type: TYPE, repl: { appendIndex: 0 }, cells: 1 });
  let now = await state();
  assert.deepEqual([now.cells, now.dirty, now.title], [[['javascript', '']], false, 'Sum REPL']);
  assert.deepEqual(now.tab, ['NotebookEditorTabInput', TYPE, URI]);
  assert.deepEqual([now.editor, now.visible], [{ appendIndex: 0 }, ['']]);
  assert.match(now.active, /^vscode-notebook-cell:/);

  type('1+2', 2);
  now = await state();
  assert.deepEqual([now.cells, now.visible], [[['javascript', '1+2']], ['1+2']]);
  type('', 3);
  add(handle + 1, '1+2');
  assert.match((await output(handle + 1)).output, /sum 3/);
  now = await state();
  assert.deepEqual([now.cells, now.orders, now.dirty], [[['javascript', '1+2'], ['javascript', '']], [1, null], false]);
  assert.deepEqual(now.editor, { appendIndex: 1 });
  let menus;
  do { menus = await h.next('menus'); } while (!menus.notebook?.items?.length);
  assert.deepEqual(menus.notebook.items.map(item => item.id), ['test.replBar']);
  await h.stop();
});

test('an extension runs code above the box, and what is in it', async t => {
  const { h, open, run, state, type, output } = await setup(t);
  // Code that ran is followed by a new box, and code that did not is the text of the box.
  const book = await open(true, ['1', '2']);
  assert.equal(book.title, 'REPL - 1');
  assert.deepEqual([book.cells.map(cell => cell.text), book.input.text], [['1'], '2']);
  assert.deepEqual((await h.message()).repl, { appendIndex: 1 });
  type('half', 2);
  run('append', '5+6');
  const edit = await h.next('notebookEdits');
  assert.deepEqual(edit.edits[0].before, [0]);
  assert.deepEqual([edit.edits[0].splices[0].index, edit.edits[0].splices[0].cells[0].text], [1, '5+6']);
  h.result(edit, [1]);
  assert.match((await output(2)).output, /sum 11/);
  assert.deepEqual(await h.message(), { done: true, appendIndex: 1 });
  assert.deepEqual((await state()).cells.map(cell => cell[1]), ['1', '5+6', 'half']);
  // The box stays the last cell.
  run('replace');
  assert.equal(await h.message(), false);
  run('run');
  const shown = await h.next('notebook');
  assert.deepEqual([shown.event.op, shown.event.id], ['reveal', book.id]);
  h.result(shown);
  const command = await h.next('nativeCommand');
  assert.equal(command.id, 'repl.execute');
  h.result(command);
  await h.stop();
});

test('extensions know every editor of a REPL as one', async t => {
  const { h, open, state, send } = await setup(t);
  const { id, title, untitledUri: uri, viewType, input } = await open('Sum REPL');
  await h.message();
  const views = [id, id + ':1'];
  send('editor', { view: views[1], selections: [], like: id });
  h.send({ type: 'tabs', active: 1, groups: views.map((_, i) => ({ id: i + 1, active: i, indices: [i] })),
    tabs: views.map(view => ({ id: 'notebook:' + view, notebookId: id, view, kind: 'notebook', title, uri, viewType, cell: input.uri })) });
  const { editor, visible, active } = await state();
  assert.deepEqual([editor, visible], [{ appendIndex: 0 }, ['', '']]);
  assert.match(active, /^vscode-notebook-cell:/);
  await h.stop();
});

test('a REPL comes back after a restart, and leaves nothing when it closes', async t => {
  const first = await setup(t);
  const { input } = await first.open('Sums');
  await first.h.message();
  first.add(1, '20+3');
  await first.output(1);
  first.type('half a th', 2);
  await first.state();
  await first.h.stop();
  const { h, reopen, state, add, output, send, run } = await setup(t, undefined, first.p);
  const book = await reopen(input.backup);
  assert.deepEqual([book.title, book.untitledUri, book.page, book.viewType], ['Sums', URI, true, TYPE]);
  assert.deepEqual([book.input.text, book.input.backup, book.input.repl], ['half a th', input.backup, true]);
  const [cell] = book.cells;
  assert.deepEqual([cell.text, cell.order], ['20+3', 1]);
  assert.match(cell.output, /sum 23/);
  const now = await state();
  assert.deepEqual([now.cells.map(cell => cell[1]), now.dirty, now.editor], [['20+3', 'half a th'], false, { appendIndex: 1 }]);
  add(book.nextHandle, '5+5');
  assert.match((await output(book.nextHandle)).output, /sum 10/);
  // Another notebook doesn't get its address.
  run('open', true);
  const other = await h.next('notebook');
  assert.deepEqual([other.event.title, other.event.untitledUri], ['REPL - 2', URI.replace('1', '2')]);
  h.result(other);
  await h.message();
  send('close');
  await state();
  await h.stop();
  assert.deepEqual([existsSync(input.backup), existsSync(other.event.input.backup)], [false, true]);
});

test('a REPL of a file, and one that asks before it closes, keep what changes', async t => {
  const { p, h, open, run, state, type, send, add, output } = await setup(t, { 'interactiveWindow.promptToSaveOnClose': true });
  const path = join(p.root, 'sums.gpnb');
  writeFileSync(path, JSON.stringify({ cells: [{ kind: 'code', language: 'javascript', text: '1' }] }));
  const book = await open(true, null, path);
  assert.deepEqual([book.path, book.title, book.cells, book.input.text], [path, 'REPL - sums.gpnb', [], '1']);
  assert.deepEqual([book.input.scratch, book.input.backup], [false, undefined]);
  await h.message();
  type('1+1', 2);
  assert.equal((await state()).dirty, true);
  send('save');
  let saved;
  do { saved = (await h.next('notebook')).event; } while (saved.op !== 'saved');
  assert.equal(saved.clean, true);
  assert.equal(JSON.parse(readFileSync(path)).cells[0].text, '1+1');
  send('close');
  run('open', 'Sums');
  const other = await h.next('notebook');
  assert.deepEqual([other.event.input.scratch, existsSync(other.event.input.backup)], [false, true]);
  h.result(other, null, false);
  await h.next('error');
  await h.stop(/Error: Could not show notebook editor/g);
});
