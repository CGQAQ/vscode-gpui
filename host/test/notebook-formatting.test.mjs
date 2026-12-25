import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { setTimeout } from 'node:timers/promises';
import { launch, project } from './helpers.mjs';

const formatters = resolve('test/cell-formatting-fixture');
const kernel = resolve('test/jupyter-kernel-fixture');
const python = { kernelspec: { display_name: 'Python 3', language: 'python', name: 'python3' }, language_info: { name: 'python' } };
const cell = (source, language) => ({ cell_type: 'code', execution_count: null, id: source.slice(0, 8).replace(/\W/g, '') || 'x',
  metadata: language ? { vscode: { languageId: language } } : {}, outputs: [], source: [source] });
const text = source => ({ cell_type: 'markdown', id: 'words', metadata: {}, source: [source] });

/** A notebook in a workbench that makes every change it is asked for. */
async function start(t, cells, settings = {}, ...extensions) {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_NOTEBOOKS: '1' };
  mkdirSync(join(p.root, '.vscode'));
  const file = join(p.root, '.vscode', 'settings.json');
  writeFileSync(file, JSON.stringify(settings));
  const path = join(p.root, 'a.ipynb');
  writeFileSync(path, JSON.stringify({ cells, metadata: python, nbformat: 4, nbformat_minor: 5 }, null, 1));
  const h = await launch(t, p, formatters, ...extensions);
  h.send({ type: 'notebook', op: 'open', path });
  const { event: book } = await h.next('notebook');
  h.send({ type: 'notebook', op: 'focus', id: book.id });
  const send = (op, fields) => h.send({ type: 'notebook', id: book.id, op, ...fields });
  let revision = book.revision;
  const type = (handle, text) => { revision++; send('text', { handle, text }); };
  const { before, after } = book.address;
  const key = handle => before + 'W' + handle + after;
  /** The editor found this indentation in a cell. */
  const indented = (handle, tabSize) =>
    h.send({ type: 'editorOptions', path: key(handle), version: 1, indentation: { tabSize, insertSpaces: true } });
  return {
    h, p, file, send, type, key, indented,
    async write() {
      const request = await h.next('cellTexts');
      assert.deepEqual(request.edits.map(({ id, revision }) => [id, revision]), [[book.id, revision]]);
      const { cells } = request.edits[0];
      for (const { handle, text } of cells) type(handle, text);
      h.result(request);
      return cells.map(({ handle, text }) => [handle, text]);
    },
    async tidy() {
      const request = await h.next('tidyCells');
      assert.deepEqual([request.id, request.revision], [book.id, revision]);
      h.result(request);
      return request.step;
    },
    async saved() {
      for (;;) {
        const { event } = await h.next('notebook');
        assert.notEqual(event.op, 'failed', event.message);
        if (event.op === 'saved') {
          assert.deepEqual([event.clean, event.revision], [true, revision]);
          return JSON.parse(readFileSync(path, 'utf8')).cells.map(cell => cell.source.join(''));
        }
      }
    },
  };
}

test('a notebook is formatted, and a question offers to choose between formatters', async t => {
  const { h, p, send, type, write, key, indented } = await start(t, [cell('>x=1'), text('a=b'), cell('>y=2'), cell('z', 'julia')]);
  // The editor makes the change to one cell as it does in files.
  indented(2, 3);
  h.send({ type: 'format', path: key(2) });
  const edit = await h.next('edit');
  assert.deepEqual([edit.path, edit.text], [key(2), '   y = 2']);
  h.result(edit, undefined, false);
  await h.next('error');

  send('format');
  const question = await h.next('modalMessage');
  assert.equal(question.text, 'Configure Default Formatter');
  assert.match(question.detail, /multiple formatters for 'Julia' files/);
  h.result(question, 0);
  const pick = await h.next('pick');
  assert.deepEqual([pick.placeholder, pick.items.length], ["Select a default formatter for 'Julia' files", 2]);
  // The newest one is the first in the list.
  h.result(pick, 0);
  assert.deepEqual(await write(), [[0, '    x = 1'], [2, '   y = 2'], [3, '# second\nz']]);
  assert.deepEqual(JSON.parse(readFileSync(join(p.dir, 'state/settings.json'), 'utf8')),
    { '[julia]': { 'editor.defaultFormatter': 'code-gpui.cell-formatting-fixture' } });

  // An extension that formats whole notebooks comes first.
  h.command('test.wholeFormatter');
  assert.equal(await h.message(), 'ready');
  type(0, 'loud = 1');
  type(2, 'loud=2');
  send('format');
  assert.deepEqual(await write(), [[0, 'LOUD = 1'], [2, 'LOUD=2']]);
  await h.stop(/Error: Document changed before formatting completed/g);
});

test('a save trims, runs code actions, formats and fixes the last lines', async t => {
  const book = await start(t, [cell('old=bad  '), text('old bad  '), cell('here=bad'), cell('z', 'julia')], {
    'files.trimTrailingWhitespace': true, 'notebook.insertFinalNewline': true, 'notebook.formatOnSave.enabled': true,
    'notebook.codeActionsOnSave': { 'source.fixAll': 'explicit', 'notebook.source': true, 'source.everywhere': 'explicit' },
  });
  book.send('save');
  assert.equal(await book.tidy(), 'whitespace');
  assert.deepEqual(await book.write(), [[0, 'new=bad  '], [1, 'new bad  ']]);
  assert.deepEqual(await book.write(), [[0, 'new=good  ']]);
  // An action of the first cell reaches into the third one, so it is left out.
  assert.deepEqual(await book.write(), [[2, 'here=good']]);
  assert.deepEqual(await book.write(), [[2, 'there=good']]);
  // Nobody is asked for the formatter of the last cell.
  assert.match((await book.h.next('message')).text, /multiple formatters for 'Julia' files/);
  assert.deepEqual(await book.write(), [[0, 'new = good  '], [2, 'there = good']]);
  assert.equal(await book.tidy(), 'ending');
  assert.deepEqual(await book.saved(), ['new = good  ', 'new bad  ', 'there = good', 'z']);
  await book.h.stop(/Error: A code action for one cell cannot change others\./g);
});

test('Auto Save leaves out what could disturb the user, and a raw save leaves out everything', async t => {
  const book = await start(t, [cell('old=bad'), cell('b=2')], {
    'files.trimTrailingWhitespace': true, 'notebook.insertFinalNewline': true, 'notebook.formatOnSave.enabled': true,
    'notebook.codeActionsOnSave': { 'source.fixAll': 'explicit' },
  });
  const tidied = async () => {
    const request = await book.h.next('tidyCells');
    book.h.result(request);
    return [request.step, request.typing];
  };
  book.send('save', { reason: 'afterDelay' });
  assert.deepEqual([await tidied(), await tidied()], [['whitespace', true], ['ending', true]]);
  assert.deepEqual(await book.saved(), ['old=bad', 'b=2']);
  book.send('save', { reason: 'focusChange' });
  assert.deepEqual(await tidied(), ['whitespace', false]);
  assert.deepEqual(await book.write(), [[0, 'old = bad'], [1, 'b = 2']]);
  assert.deepEqual(await tidied(), ['ending', false]);
  assert.deepEqual(await book.saved(), ['old = bad', 'b = 2']);
  book.type(1, 'b=3');
  book.send('save', { reason: 'manual', raw: true });
  assert.deepEqual(await book.saved(), ['old = bad', 'b=3']);
  await book.h.stop();
});

test('a save without these settings changes nothing, and excluded actions do not run', async t => {
  const none = { source: 'explicit', 'source.fixAll': 'never', 'notebook.source.words': false };
  for (const settings of [{}, { 'notebook.codeActionsOnSave': none }]) {
    const book = await start(t, [cell('old=bad')], settings);
    book.send('save');
    assert.deepEqual(await book.saved(), ['old=bad']);
    await book.h.stop();
  }
});

test('cells are formatted before they run if the setting asks for it', async t => {
  const book = await start(t, [cell('print a=1'), cell('b=2')], { 'notebook.formatOnCellExecution': true }, kernel);
  book.send('run', { handle: 0 });
  assert.deepEqual(await book.write(), [[0, 'print a = 1']]);
  for (;;) {
    const { event } = await book.h.next('notebook');
    if (event.op !== 'output' || event.running || !event.success) continue;
    assert.deepEqual([event.handle, event.output], [0, 'a\n=\n1']);
    break;
  }
  await book.h.stop();
});

test('the indentation of cells is a setting, and can be converted', async t => {
  const book = await start(t, [cell('if a:\n    b\n      c'), cell('d')],
    { 'notebook.editorOptionsCustomizations': { 'editor.tabSize': 2, 'editor.lineNumbers': 'on' } });
  const { h } = book;
  book.indented(0, 2);
  let before = readFileSync(book.file, 'utf8');
  const settings = async () => {
    let now;
    while ((now = readFileSync(book.file, 'utf8')) === before) await setTimeout(20);
    before = now;
    return JSON.parse(now)['notebook.editorOptionsCustomizations'];
  };
  book.send('indent', { command: 'convertIndentationToTabs' });
  assert.deepEqual(await book.write(), [[0, 'if a:\n\t\tb\n\t\t\tc']]);
  assert.deepEqual(await settings(), { 'editor.tabSize': 2, 'editor.lineNumbers': 'on', 'editor.insertSpaces': false });
  book.send('indent');
  const actions = await h.next('pick');
  assert.deepEqual(actions.items.map(item => item.label), ['Indent Using Tabs', 'Indent Using Spaces',
    'Change Tab Display Size', 'Convert Indentation to Tabs', 'Convert Indentation to Spaces']);
  h.result(actions, 1);
  const sizes = await h.next('pick');
  assert.deepEqual([sizes.placeholder, sizes.items.length], ['Select Tab Size for Current File', 8]);
  h.result(sizes, 2);
  assert.deepEqual(await settings(),
    { 'editor.tabSize': 3, 'editor.lineNumbers': 'on', 'editor.insertSpaces': true, 'editor.indentSize': 3 });
  await h.stop();
});
