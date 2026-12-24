import assert from 'node:assert/strict';
import test from 'node:test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { launch, project } from './helpers.mjs';

async function setup(t, settings, texts) {
  const p = project(t);
  mkdirSync(join(p.dir, 'state'), { recursive: true });
  writeFileSync(join(p.dir, 'state', 'settings.json'), JSON.stringify(settings));
  const h = await launch(t, p, '../examples/notebook-extension', 'test/variables-fixture');
  const run = (...args) => h.send({ type: 'command', id: 'test.names', args });
  let book;
  function tabs() {
    h.send({ type: 'tabs', active: 0, groups: [{ id: 1, active: 0, indices: [0] }], tabs: [{ id: 'notebook:' + book.id, notebookId: book.id,
      kind: 'notebook', title: book.title, path: book.path, uri: book.untitledUri, viewType: book.viewType, cell: book.input?.uri }] });
  }
  if (texts) {
    const path = join(p.root, 'names.gpnb');
    writeFileSync(path, JSON.stringify({ cells: texts.map(text => ({ kind: 'code', language: 'javascript', text })) }));
    h.send({ type: 'notebook', op: 'open', path });
    ({ event: book } = await h.next('notebook'));
    tabs();
    h.send({ type: 'notebook', op: 'focus', id: book.id });
  }
  const send = (op, fields) => h.send({ type: 'notebook', op, id: book?.id, ...fields });
  /** Rows as text, once there are the ones that a check waits for. */
  async function rows(...wanted) {
    for (;;) {
      const event = await h.next('notebookVariables');
      const seen = event.rows.map(({ depth, name, value, open }) => '  '.repeat(depth) + (open ? '- ' : '') + `${name} ${value}`.trim());
      if (wanted.every((row, i) => seen[i] === row) && (wanted.length || !seen.length)) return event;
    }
  }
  const open = (row, open = true) => send('variableOpen', { key: row.key, open });
  const questions = async () => {
    run('questions');
    return (await h.message()).questions;
  };
  /** What a cell shows at the ends of its lines. */
  async function values(index, text = texts[index], version = 1) {
    const { before, after } = book.address, path = `${before}W${index}${after}`, lines = text.split('\n');
    const end = { line: lines.length - 1, character: lines.at(-1).length };
    h.send({ type: 'inlayHints', session: 1, path, version, start: { line: 0, character: 0 }, end });
    return (await h.next('inlayHints')).items.map(({ position, label }) => `${position.line}:${position.character} ${label}`);
  }
  async function ran(handle) {
    for (;;) {
      const { event } = await h.next('notebook');
      if (event.op === 'output' && event.handle === handle && !event.running && event.success != null) return;
    }
  }
  async function shown(book_) {
    book = book_;
    tabs();
  }
  return { h, run, send, rows, open, questions, values, ran, shown };
}

test('the view follows the cells that run, and only asks while someone looks', async t => {
  const { h, run, send, rows, open, questions } = await setup(t, { 'notebook.variablesView': true }, ['a = 1\nmany = [1, {"b": 2}]']);
  send('run', { handles: [0] });
  assert.equal((await rows()).repl, false);
  const before = await questions();
  await pause(300);
  assert.equal(await questions(), before);
  send('variableView', { shown: true });
  let event = await rows('a 1', 'many 2 items');
  assert.deepEqual(event.rows[0], { key: 'a', depth: 0, name: 'a', value: '1', kind: 'number', expands: false, open: false });
  assert.deepEqual([event.rows[1].expands, event.rows[1].menu.map(({ id, title }) => [id, title])], [true, [['test.showRows', 'Show Rows']]]);
  open(event.rows[1]);
  event = await rows('a 1', '- many 2 items', '  [0] 1', '  [1] {"b":2}');
  open(event.rows[3]);
  event = await rows('a 1', '- many 2 items', '  [0] 1', '  - [1] {"b":2}', '    b 2');

  // What is open stays open, also when the numbers of the rows are new.
  run('set', 'a', 2);
  event = await rows('a 2', '- many 2 items', '  [0] 1', '  - [1] {"b":2}', '    b 2');
  h.send({ type: 'command', id: '_executeNotebookVariableProvider', args: [] });
  open(event.rows[1], false);
  event = await rows('a 2', 'many 2 items');
  open(event.rows[1]);
  await rows('a 2', '- many 2 items', '  [0] 1', '  - [1] {"b":2}', '    b 2');

  send('variableCommand', { key: event.rows[1].key, command: 'test.showRows' });
  const { source, ...variable } = await h.message();
  assert.match(source, /^file:.*names\.gpnb$/);
  assert.deepEqual(variable, { name: 'many', value: '2 items', type: 'list', expression: 'many', language: 'javascript', extensionId: 'gpui.variables-fixture' });

  // Long lists come in parts.
  run('set', 'many', 0, 250);
  event = await rows('a 2', '- many 250 items', '  [0..99]', '  [100..199]', '  [200..249]');
  open(event.rows[4]);
  event = await rows('a 2', '- many 250 items', '  [0..99]', '  [100..199]', '  - [200..249]', '    [200] 200');
  assert.equal(event.rows.length, 55);

  send('variableView', { shown: false });
  const last = await questions();
  run('set', 'a', 3);
  await pause(300);
  assert.equal(await questions(), last);
  send('close');
  await rows();
  await h.stop();
});

test('a REPL shows its variables without the setting, and a notebook does not', async t => {
  const { h, run, send, rows, ran, shown } = await setup(t, {}, ['a = 1']);
  send('run', { handles: [0] });
  await ran(0);
  assert.ok(!h.pendingTypes().includes('notebookVariables'));
  run('run', 'notebook.openVariablesView');
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(({ label, detail }) => [label, detail]), [['a', '1']]);
  h.result(pick, undefined, false);
  run('repl', 'Names');
  const event = await h.next('notebook');
  await shown(event.event);
  h.result(event);
  send('variableView', { shown: true });
  send('arrange', { order: [5], cells: [{ handle: 5, language: 'javascript', markup: false, text: 'b = 2' }] });
  send('run', { handles: [5] });
  assert.equal((await rows('a 1', 'b 2')).repl, true);
  run('run', 'notebook.openVariablesView');
  const native = await h.next('nativeCommand');
  assert.equal(native.id, 'workbench.notebook.variables.focus');
  h.result(native);
  await h.stop();
});

test('cells show values where their variables come last, until the text changes', async t => {
  const { h, run, send, values, ran } = await setup(t, { 'notebook.inlineValues': 'on' },
    ['a = 1\nb = 2\na = 3\n// b', 'function f() {\n  a\n}\nb = 5']);
  assert.deepEqual(await values(0), []);
  send('run', { handles: [0] });
  await ran(0);
  while (!(await h.next('refreshInlayHints')).enabled);
  assert.deepEqual(await values(0), ['1:5 b = 2', '2:5 a = 3']);
  send('run', { handles: [1] });
  await ran(1);
  await h.next('refreshInlayHints');
  assert.deepEqual(await values(1), ['3:5 b = 5']);
  assert.deepEqual(await values(0), ['1:5 b = 2', '2:5 a = 3']);
  send('text', { handle: 0, text: 'a = 1', version: 2 });
  assert.deepEqual(await values(0, 'a = 1', 2), []);

  // An extension for the language knows better.
  run('values');
  await h.message();
  send('run', { handles: [1] });
  await ran(1);
  await h.next('refreshInlayHints');
  assert.deepEqual(await values(1), ['0:14 4 lines to 3:5, a = 3']);
  run('run', 'notebook.clearAllInlineValues');
  while ((await h.next('refreshInlayHints')).enabled);
  assert.deepEqual(await values(1), []);
  await h.stop();
});

test('without the setting, or with auto and no extension, no cell shows values', async t => {
  for (const settings of [{}, { 'notebook.inlineValues': 'auto' }]) {
    const { h, send, values, ran } = await setup(t, settings, ['a = 1']);
    send('run', { handles: [0] });
    await ran(0);
    await pause(200);
    assert.deepEqual(await values(0), []);
    await h.stop();
  }
});
