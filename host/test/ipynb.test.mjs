import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileUri, fsPath, launch, project } from './helpers.mjs';

const esc = '\u001b';
const kernel = resolve('test/jupyter-kernel-fixture');
const python = { kernelspec: { display_name: 'Python 3', language: 'python', name: 'python3' }, language_info: { name: 'python' } };
const file = (cells, minor = 5) => ({ cells, metadata: python, nbformat: 4, nbformat_minor: minor });
const code = (source, outputs = [], more) =>
  ({ cell_type: 'code', execution_count: null, id: 'code', metadata: {}, outputs, source, ...more });

const data = (value, metadata = {}) => ({ data: value, metadata, output_type: 'display_data' });

async function start(t, name, text, ...extensions) {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_NOTEBOOKS: '1' };
  const path = join(p.root, name);
  writeFileSync(path, text);
  const h = await launch(t, p, ...extensions);
  h.send({ type: 'notebook', op: 'open', path });
  const { event: book } = await h.next('notebook');
  const send = (op, fields) => h.send({ type: 'notebook', id: book.id, op, ...fields });
  const until = async op => {
    for (;;) {
      const { event } = await h.next('notebook');
      if (event.op === op) return event;
      assert.notEqual(event.op, 'failed', event.message);
    }
  };
  return { h, p, path, book, send, until, read: () => readFileSync(path, 'utf8') };
}

for (const [name, indent] of [['one space', ' '], ['two spaces', '  '], ['a tab', '\t']]) {
  test('a Jupyter notebook keeps its indentation of ' + name, async t => {
    const cells = [
      { attachments: { 'a.png': { 'image/png': 'iVBORw0KGgo=' } }, cell_type: 'markdown', id: 'text', metadata: {},
        source: ['# Title\n', '![x](attachment:a.png)'] },
      code(['x = 1\n', 'x'], [
        { name: 'stdout', output_type: 'stream', text: ['1\n', '2'] },
        { data: { 'image/png': 'iVBORw0KGgo=', 'text/plain': ['<Figure>'] }, metadata: {}, output_type: 'display_data' },
      ], { execution_count: 7, metadata: { tags: ['keep'] } }),
    ];
    const text = JSON.stringify(file(cells), null, indent) + '\n';
    const { h, book, send, until, read } = await start(t, 'a.ipynb', text);
    assert.equal(book.viewType, 'jupyter-notebook');
    assert.deepEqual(book.cells.map(({ markup, language, order }) => [markup, language, order]),
      [[true, 'markdown', undefined], [false, 'python', 7]]);
    assert.deepEqual(book.cells[0].attachments, { 'a.png': 'data:image/png;base64,iVBORw0KGgo=' });
    assert.deepEqual(book.cells[1].previews.map(({ text, mime, data }) => [text, mime, data]),
      [['1\n2', undefined, undefined], ['<Figure>', 'image/png', 'iVBORw0KGgo=']]);
    send('text', { handle: 1, text: 'x = 2\nx' });
    send('save');
    assert.equal((await until('saved')).clean, true);
    assert.equal(read(), text.replace('x = 1', 'x = 2'));
    await h.stop();
  });
}

test('the workbench hears of pictures that a cell gets later', async t => {
  const cells = [{ cell_type: 'markdown', id: 'text', metadata: {}, source: ['Look'] }];
  const { h, book, send, until } = await start(t, 'late.ipynb', JSON.stringify(file(cells), null, 1), 'test/notebook-edit-fixture');
  assert.equal(book.cells[0].attachments, undefined);
  send('focus');
  const attachments = { 'a.png': { 'image/png': 'aGk=' } };
  h.send({ type: 'command', id: 'test.notebookMetadata', args: [{ 0: { id: 'text', metadata: {}, attachments } }] });
  const { step } = await until('metadata');
  await h.message();
  // They count as soon as the text shows one, and until they are taken back.
  send('text', { handle: 0, text: 'Look: ![a](attachment:a.png)' });
  const told = { id: book.id, op: 'attachments', handle: 0 };
  assert.deepEqual(await until('attachments'), { ...told, attachments: { 'a.png': 'data:image/png;base64,aGk=' } });
  send('metadata', { step, undo: true });
  assert.deepEqual(await until('attachments'), { ...told, attachments: {} });
  send('metadata', { step, undo: false });
  assert.deepEqual(Object.keys((await until('attachments')).attachments), ['a.png']);
  await h.stop();
});

test('new cells get ids, other languages are noted, and old files stay without ids', async t => {
  for (const minor of [5, 2]) {
    const { id, ...old } = code('first');
    const { h, send, until, read } = await start(t, 'ids.ipynb', JSON.stringify(file([minor === 5 ? { id, ...old } : old], minor), null, 1));
    send('arrange', { order: [0, 1, 2], cells: [
      { handle: 1, language: 'python', markup: false, text: 'second' },
      { handle: 2, language: 'julia', markup: false, text: 'third' },
    ] });
    // The ids come from the extension, after it heard of the cells. A save
    // waits for them.
    send('save');
    await until('saved');
    const { cells } = JSON.parse(read());
    assert.deepEqual(cells.map(cell => cell.source), [['first'], ['second'], ['third']]);
    assert.equal(cells[2].metadata.vscode.languageId, 'julia');
    if (minor === 5) {
      assert.equal(cells[0].id, 'code');
      assert.match(cells[1].id, /^[0-9a-f]{8}$/);
      assert.notEqual(cells[1].id, cells[2].id);
    } else assert.ok(cells.every(cell => !('id' in cell)));
    await h.stop();
  }
});

test('outputs show their best form, and the text of printed pieces is one', async t => {
  const stack = [`${esc}[0;31mValueError${esc}[0m`, `${esc}[1;32m----> 1${esc}[0;31m ${esc}[38;5;28mraise${esc}[0m${esc}[43mx${esc}[49m`, 'ValueError: no'];
  const outputs = [
    { name: 'stdout', output_type: 'stream', text: [`${esc}[32mgreen${esc}[0m\n`] },
    { name: 'stderr', output_type: 'stream', text: ['warning\n'] },
    { ename: 'ValueError', evalue: 'no', output_type: 'error', traceback: stack },
    data({ 'text/plain': ['frame'], 'text/html': ['<b>frame</b>'] }),
    data({ 'text/plain': ['<JSON>'], 'application/json': { a: [1] } }),
    data({ 'text/latex': ['$x$'], 'text/plain': ['x'] }),
    data({ 'application/vnd.unknown': 'data' }),
    data({ 'text/markdown': ['*hi*'] }),
  ];
  const { h, p, book, send, until } = await start(t, 'out.ipynb', JSON.stringify(file([code('1', outputs)]), null, 1));
  const parts = book.cells[0].previews;
  assert.deepEqual(parts.map(part => [part.mime, part.renderer?.id, part.choices]), [
    [undefined, undefined, undefined], ['application/vnd.code.notebook.error', undefined, undefined],
    ['text/html', 'vscode.builtin-renderer', 2], ['application/json', undefined, 2], ['text/latex', undefined, 2],
    ['application/vnd.unknown', undefined, undefined], ['text/markdown', undefined, undefined],
  ]);
  assert.equal(parts[0].text, `${esc}[32mgreen${esc}[0m\nwarning\n`);
  assert.equal(parts[1].header, 'ValueError: no');
  assert.equal(parts[1].text, `${esc}[0;31mValueError${esc}[0m\n${esc}[1;32m----> 1${esc}[0;31m ${esc}[39mraise${esc}[0mx\nValueError: no`);
  // Formulas are drawn as in Markdown.
  assert.deepEqual([parts[4].text, atob(parts[4].data)], ['x', '$x$']);
  assert.equal(parts[2].text, 'frame');
  assert.equal(parts[3].text, '{\n  "a": [\n    1\n  ]\n}');

  const ask = async (action, output) => {
    send('output', { handle: 0, action, output });
    return (await until('outputData'));
  };
  assert.equal((await ask('copy', parts[0].id)).text, `${esc}[32mgreen${esc}[0m\nwarning`);
  assert.equal((await ask('copy', parts[1].id)).text, 'ValueError\n----> 1 raisex\nValueError: no');
  assert.equal((await ask('copy', parts[2].id)).text, '<b>frame</b>');
  assert.match((await ask('open')).text, /^Cell output 1 of 6\n.*green/);

  // The choice counts for this output here, and for others of its kind that come later.
  send('output', { handle: 0, action: 'pick', output: parts[2].id });
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(item => [item.label, item.description, item.picked]),
    [['text/html', 'Currently Active', true], ['text/plain', undefined, false]]);
  h.result(pick, 1);
  const { view, handle, part } = await until('presented');
  assert.deepEqual([view, handle, part.id], [book.id, 0, parts[2].id]);
  assert.deepEqual([part.mime, part.text, part.renderer], ['text/plain', 'frame', undefined]);
  assert.equal((await ask('copy', parts[2].id)).text, 'frame');
  h.send({ type: 'notebook', op: 'saveOrder' });
  h.result(await h.next('pick'), 1);
  const settings = join(p.root, '.vscode', 'settings.json');
  await h.next('refreshDocumentLinks');
  assert.deepEqual(JSON.parse(readFileSync(settings, 'utf8'))['notebook.displayOrder'], ['text/plain']);
  await h.stop();
});

test('a screen reader gets formatted text before a web page', async t => {
  const outputs = [
    data({ 'text/html': ['<b>frame</b>'], 'text/markdown': ['**frame**'], 'text/plain': ['frame'] }),
    data({ 'text/html': ['<i>only</i>'], 'text/plain': ['only'] }),
  ];
  const text = JSON.stringify(file([code('1', outputs)]), null, 1);
  const { h, book, until } = await start(t, 'reader.ipynb', text);
  const mimes = parts => parts.map(part => part.mime);
  assert.deepEqual(mimes(book.cells[0].previews), ['text/html', 'text/html']);
  h.send({ type: 'windowState', reader: true });
  assert.deepEqual(mimes((await until('output')).previews), ['text/markdown', 'text/html']);
  h.send({ type: 'windowState', reader: true });
  h.send({ type: 'windowState', reader: false });
  assert.deepEqual(mimes((await until('output')).previews), ['text/html', 'text/html']);
  await h.stop();
});

test('a stack that was made to be slow does not hold up the host', async t => {
  const digits = '1'.repeat(200_000);
  const traceback = [`${esc}[0;32m${digits}`, `${esc}[38;`.repeat(50_000), `${esc}[0;32m${digits}`];
  const outputs = [{ ename: 'E', evalue: 'x', output_type: 'error', traceback }];
  const before = Date.now();
  const { h, book } = await start(t, 'slow.ipynb', JSON.stringify(file([code('1', outputs)]), null, 1));
  assert.ok(Date.now() - before < 10_000);
  assert.equal(book.cells[0].previews[0].cut, true);
  await h.stop();
});

test('a run prints in pieces, counts, and is saved like Jupyter saves it', async t => {
  const { h, book, send, until, read } = await start(t, 'run.ipynb',
    JSON.stringify(file([code('progress', [], { execution_count: 4 }), code('fail', [], { id: 'fail' })]), null, 1), kernel);
  const settle = async handle => {
    let event;
    do { event = await until('output'); } while (event.handle !== handle || event.running);
    return event;
  };
  assert.equal(book.cells[0].order, 4);
  send('run', { handle: 0 });
  const done = await settle(0);
  assert.deepEqual([done.order, done.success, done.output], [1, true, 'done']);
  send('run', { handle: 1 });
  // The number of the run gets into the file, no matter who types meanwhile.
  send('text', { handle: 0, text: 'progress more' });
  const failed = await settle(1);
  assert.deepEqual([failed.order, failed.success, failed.previews[0].header], [2, false, 'ValueError: no such number']);
  send('save');
  await until('saved');
  const { cells } = JSON.parse(read());
  assert.deepEqual(cells.map(cell => cell.execution_count), [1, 2]);
  assert.deepEqual(cells[0].outputs, [{ name: 'stdout', output_type: 'stream', text: ['done\n'] }]);
  assert.deepEqual([cells[1].outputs[0].ename, cells[1].outputs[0].evalue, cells[1].outputs[0].traceback.length], ['ValueError', 'no such number', 6]);
  await h.stop();
});

test('a new Jupyter notebook has one empty cell and a place to be saved', async t => {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_NOTEBOOKS: '1' };
  const h = await launch(t, p);
  h.command('ipynb.newUntitledIpynb');
  const opened = await h.next('notebook');
  const { event: book } = opened;
  if (opened.requestId !== undefined) h.result(opened);
  assert.deepEqual([book.viewType, book.path, book.dirty, book.title], ['jupyter-notebook', undefined, true, 'Untitled-1.ipynb']);
  assert.deepEqual(book.cells.map(({ language, text }) => [language, text]), [['python', '']]);
  const path = join(p.root, 'new.ipynb');
  h.send({ type: 'notebook', op: 'saveAs', id: book.id, path });
  assert.equal((await h.next('notebook')).event.path, path);
  const { cells, nbformat, nbformat_minor: minor } = JSON.parse(readFileSync(path, 'utf8'));
  assert.deepEqual([nbformat, minor, cells.length], [4, 5, 1]);
  assert.match(cells[0].id, /^[0-9a-f]{8}$/);
  // Interactive windows are no files, so there is nothing to choose from.
  h.send({ type: 'notebook', op: 'new' });
  assert.equal((await h.next('notebook')).event.viewType, 'jupyter-notebook');
  await h.stop();
});

test('New File… offers a notebook, and a notebook can be opened as text', async t => {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_NOTEBOOKS: '1' };
  const path = join(p.root, 'a.ipynb');
  writeFileSync(path, JSON.stringify(file([code('1')]), null, 1));
  const h = await launch(t, p);
  const [entry, ...others] = (await h.next('menus')).create;
  assert.deepEqual([entry.id, entry.group, entry.title, others], ['ipynb.newUntitledIpynb', 'notebook', 'Jupyter Notebook', []]);
  const uri = { $mid: 1, scheme: 'file', path: decodeURIComponent(new URL(fileUri(path)).pathname) };
  const run = (id, ...args) => h.send({ type: 'command', id, args: [uri, ...args] });
  const reopened = async notebook =>
    assert.deepEqual(await h.next('reopenAs'), { type: 'reopenAs', path: fsPath(path), notebook,
      ...notebook && { viewType: 'jupyter-notebook' } });

  // Without a tab for the notebook, its text is a file like others.
  run('vscode.openWith', 'default');
  const text = await h.next('open');
  assert.equal(text.path, fsPath(path));
  h.send({ type: 'document', path, languageId: 'json', active: true, dirty: false, text: readFileSync(path, 'utf8'), version: 1 });
  h.result(text);
  run('vscode.openWith', 'jupyter-notebook');
  await reopened(true);
  run('vscode.open');
  const opened = await h.next('notebook');
  assert.deepEqual([opened.event.op, opened.event.path], ['opened', fsPath(path)]);
  if (opened.requestId !== undefined) h.result(opened);
  const pick = async label => {
    h.send({ type: 'openEditor', path, pick: true });
    const { items, ...rest } = await h.next('pick');
    assert.deepEqual(items.map(item => item.label), ['Jupyter Notebook', 'Text Editor']);
    h.result(rest, items.find(item => item.label === label).handle);
  };
  await pick('Text Editor');
  await reopened(false);
  await pick('Jupyter Notebook');
  await reopened(true);
  await h.stop();
});

test('a page hears why a file is no notebook, and what it asked for', async t => {
  const { h, p, path, send } = await start(t, 'a.ipynb', JSON.stringify(file([code('1')]), null, 1));
  const broken = join(p.root, 'broken.ipynb');
  writeFileSync(broken, '{"cells": [');
  h.send({ type: 'notebook', op: 'open', path: broken, page: true });
  const reply = await h.next('noEditor');
  assert.deepEqual([reply.path, reply.text], [broken, undefined]);
  assert.match(reply.error, /JSON/);
  send('close');
  h.send({ type: 'notebook', op: 'open', path, page: true });
  const { event } = await h.next('notebook');
  assert.deepEqual([event.op, event.page, event.cells.length], ['opened', true, 1]);
  await h.stop();
});
