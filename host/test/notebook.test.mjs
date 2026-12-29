import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { launch, project } from './helpers.mjs';

const extension = resolve('../examples/notebook-extension');
test('Open a contributed notebook, change cells, execute a real controller and round-trip its data', async t => {
  const p = project(t);
  const path = join(p.root, 'a notebook.gpnb');
  const data = {
    metadata: { title: 'A' },
    cells: [
      { language: 'markdown', text: 'heading', metadata: { opaque: 3 }, outputs: [
        [{ mime: 'image/png', base64: 'AAH/' }],
      ] },
      { language: 'plaintext', text: 'first' },
      { language: 'plaintext', text: 'last' },
    ],
  };
  writeFileSync(path, JSON.stringify(data));
  const h = await launch(t, p, extension);
  let id;
  const send = (op, fields) => h.send({ type: 'notebook', id, op, ...fields });
  const next = async op => {
    const { event } = await h.next('notebook');
    assert.equal(event.op, op);
    if (op !== 'opened') assert.equal(event.id, id);
    return event;
  };
  send('open', { path });
  const book = await next('opened');
  id = book.id;
  assert.equal(book.viewType, 'gpui.text-notebook');
  assert.equal(book.cells[0].markup, true);
  assert.equal(book.cells[0].output, '[image/png]');
  send('focus');
  send('arrange', { order: [0, 3, 1, 2], cells: [{ handle: 3, language: 'plaintext', markup: false, text: '' }] });
  send('arrange', { order: [0, 3, 1], cells: [] });
  send('text', { handle: 3, text: '😀hello\nworld' });
  send('select', { index: 1 });
  send('run', { handle: 3 });
  let cell;
  do {
    cell = await next('output');
    assert.equal(cell.handle, 3);
  } while (cell.running);
  assert.equal(cell.success, true);
  assert.equal(cell.output, '😀HELLO\nWORLD');
  send('save');
  assert.deepEqual(await next('saved'), { id, op: 'saved', revision: 3, clean: true });
  const after = JSON.parse(readFileSync(path));
  assert.deepEqual(after.metadata, data.metadata);
  assert.deepEqual(after.cells[0].metadata, data.cells[0].metadata);
  assert.deepEqual(after.cells[0].outputs, data.cells[0].outputs);
  assert.equal(after.cells[1].order, 1);
  assert.deepEqual(after.cells.map(c => c.text), ['heading', '😀hello\nworld', 'first']);
  send('close');
  const reopen = { group: 0, index: 1, pinned: false, layout: null };
  send('open', { path, reopen, cell: 1 });
  const reopened = await next('opened');
  assert.deepEqual(reopened.reopen, reopen);
  assert.equal(reopened.cell, 1);
  assert.notEqual(reopened.id, id);
  id = reopened.id;
  assert.equal(reopened.cells[1].output, cell.output);
  writeFileSync(path, 'external changes');
  send('save');
  assert.match((await next('failed')).message, /changed on disk/);
  assert.equal(readFileSync(path, 'utf8'), 'external changes');
  send('close');
  await h.stop();
});

test('No serializer means no file writes', async t => {
  const p = project(t);
  const h = await launch(t, p, extension);
  h.send({ type: 'notebook', op: 'open', path: p.path });
  assert.match((await h.next('error')).text, /No contributed notebook/);
  assert.equal(readFileSync(p.path, 'utf8'), 'source');
  h.send({ type: 'notebook', op: 'save', id: 'unknown' });
});

test('Notebook previews choose bounded raster or Markdown alternatives and preserve output order', async t => {
  const p = project(t);
  const path = join(p.root, 'previews.gpnb');
  const item = (mime, value) => ({ mime, base64: Buffer.from(value).toString('base64') });
  const png = item('image/png', [137, 80, 78, 71]);
  const markdown = item('text/markdown', '**hello**');
  const outputs = [
    [item('text/plain', 'intro')],
    [item('text/plain', 'fallback'), png],
    [markdown],
    [item('text/html', '<script>alert(1)</script>')],
    [item('image/svg+xml', '<svg/>')],
    [item('image/jpeg', Buffer.alloc(8 * 1024 * 1024 + 1))],
    [item('text/markdown', 'a'.repeat(256 * 1024 + 1))],
  ];
  writeFileSync(path, JSON.stringify({ cells: [{ language: 'plaintext', text: '', outputs }] }));
  const h = await launch(t, p, extension);
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { cells, id } } = await h.next('notebook');
  const parts = cells[0].previews.map(({ id, choices, ...part }) => part);
  assert.deepEqual(parts, [
    { text: 'intro', mime: 'text/plain' }, { text: 'fallback', mime: png.mime, data: png.base64 },
    { text: '[text/markdown]', mime: markdown.mime, data: markdown.base64 },
    // Without the built-in renderer, nothing can show these.
    { text: '<script>alert(1)</script>', mime: 'text/html' },
    { text: 'No renderer could be found for mimetype "image/svg+xml", but one might be available on the Marketplace.', mime: 'image/svg+xml', lacks: true },
    { text: '[image/jpeg]' }, { text: '[text/markdown]' },
  ]);
  assert.deepEqual(cells[0].previews.map(part => part.choices), [undefined, 2, undefined, undefined, undefined, undefined, undefined]);
  h.send({ type: 'notebook', op: 'run', id, handle: 0 });
  let update = (await h.next('notebook')).event;
  assert.deepEqual(update.previews, cells[0].previews);
  while (update.running) update = (await h.next('notebook')).event;
  assert.equal(update.previews, undefined);
  await h.stop();
});

test('Outputs for extensions of Jupyter lead to them', async t => {
  const p = project(t);
  const path = join(p.root, 'plots.gpnb');
  const item = (mime, value) => ({ mime, base64: Buffer.from(value).toString('base64') });
  const plot = item('application/vnd.plotly.v1+json', '{}');
  const outputs = [[plot, item('text/plain', 'Figure()')], [item('application/x-riddle', '?'), item('text/plain', 'riddle')]];
  writeFileSync(path, JSON.stringify({ cells: [{ language: 'plaintext', text: '', outputs }] }));
  const h = await launch(t, p, extension);
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { cells: [cell], id } } = await h.next('notebook');
  assert.deepEqual(cell.previews.map(({ text, choices, lacks }) => [text, choices, lacks]),
    [['Figure()', 2, undefined], ['riddle', 2, undefined]]);
  const forms = async index => {
    h.send({ type: 'notebook', op: 'output', id, view: id, handle: 0, action: 'pick', output: cell.previews[index].id });
    return h.next('pick');
  };
  const riddle = await forms(1);
  assert.deepEqual(riddle.items.map(({ label, detail }) => [label, detail]),
    [['text/plain', 'Built-in'], ['application/x-riddle', 'renderer not available']]);
  h.result(riddle, 0);
  const menu = await forms(0);
  assert.equal(menu.items.length, 3);
  assert.equal(menu.items[2].label, 'Install additional renderers from the marketplace');
  h.result(menu, menu.items[2].handle);
  const { id: command, arg } = await h.next('nativeCommand');
  assert.deepEqual([command, arg], ['workbench.extensions.search', '@id:ms-toolsai.jupyter']);
  await h.stop();
});

test('Pictures share a budget across cells without dropping subsequent text', async t => {
  const p = project(t);
  const path = join(p.root, 'budget.gpnb');
  const image = [{ mime: 'image/jpeg', base64: Buffer.alloc(1024 * 1024).toString('base64') }];
  const large = [{ mime: 'image/jpeg', base64: Buffer.alloc(8 * 1024 * 1024 - 1).toString('base64') }];
  const caption = [{ mime: 'text/plain', base64: Buffer.from('caption').toString('base64') }];
  const cells = [
    { language: 'plaintext', text: '', outputs: [image, ...Array(34).fill(caption)] },
    { language: 'plaintext', text: '', outputs: Array(3).fill(large) },
    { language: 'plaintext', text: '', outputs: [large, caption] },
  ];
  writeFileSync(path, JSON.stringify({ cells }));
  const h = await launch(t, p, extension);
  h.send({ type: 'notebook', op: 'open', path });
  const { event } = await h.next('notebook');
  assert.equal(event.cells[0].previews.length, 35);
  assert.equal(event.cells[1].previews.filter(part => part.data).length, 3);
  assert.deepEqual(event.cells[2].previews.map(part => [part.text, !!part.data]), [['[image/jpeg]', false], ['caption', false]]);
  assert.equal(event.cells[2].output, '[image/jpeg]\ncaption');
  await h.stop();
});

test('Save As round-trips provider data and targets future saves at a new notebook', async t => {
  const p = project(t);
  const path = join(p.root, 'original.gpnb');
  const target = join(p.root, 'new notebook.gpnb');
  const original = JSON.stringify({ metadata: { opaque: 14 }, cells: [
    { language: 'markdown', text: '# Header', outputs: [[{ mime: 'image/png', base64: 'AAH/' }]] },
    { language: 'plaintext', text: 'initial' },
  ] });
  writeFileSync(path, original);
  const h = await launch(t, p, extension);
  const next = async op => {
    const { event } = await h.next('notebook');
    assert.equal(event.op, op);
    return event;
  };
  h.send({ type: 'notebook', op: 'open', path });
  const { id } = await next('opened');
  const send = (op, args) => h.send({ type: 'notebook', id, op, ...args });
  send('text', { handle: 1, text: 'edited 😀' });
  send('saveAs', { path });
  assert.match((await next('failed')).message, /already open/);
  send('saveAs', { path: p.path });
  assert.match((await next('failed')).message, /No contributed notebook/);
  send('saveAs', { path: target, cell: 1 });
  const copy = await next('opened');
  assert.notEqual(copy.id, id);
  assert.equal(copy.cell, 1);
  assert.deepEqual(copy.source, { id, revision: 1, unchanged: true });
  assert.equal(copy.path, target);
  assert.equal(copy.cells[1].text, 'edited 😀');
  assert.equal(JSON.parse(readFileSync(target)).metadata.opaque, 14);
  assert.equal(JSON.parse(readFileSync(target)).cells[0].outputs[0][0].base64, 'AAH/');
  send('close');
  send('text', { id: copy.id, handle: 1, text: 'second edit' });
  send('save', { id: copy.id });
  assert.equal((await next('saved')).clean, true);
  assert.equal(JSON.parse(readFileSync(target)).cells[1].text, 'second edit');
  assert.equal(readFileSync(path, 'utf8'), original);
  assert.equal(readFileSync(p.path, 'utf8'), 'source');
  await h.stop();
});

test('Save As detects concurrent edits and never overwrites a racing destination', async t => {
  const p = project(t);
  const path = join(p.root, 'original.slow');
  const target = join(p.root, 'copy.slow');
  writeFileSync(path, 'original');
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'slow', publisher: 'test', version: '1.0.0', main: './index.cjs', engines: { vscode: '^1.90.0' },
    contributes: { notebooks: [{ type: 'test.slow', selector: [{ filenamePattern: '*.slow' }] }] },
  }));
  writeFileSync(join(p.dir, 'index.cjs'), `
    const v = require('vscode');
    exports.activate = () => v.workspace.registerNotebookSerializer('test.slow', {
      deserializeNotebook: data => new v.NotebookData([new v.NotebookCellData(2, Buffer.from(data).toString(), 'plaintext')]),
      async serializeNotebook(data) {
        await v.window.showQuickPick(['Continue']);
        return Buffer.from(data.cells[0].value);
      },
    });
  `);
  const h = await launch(t, p, p.dir);
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { id } } = await h.next('notebook');
  const save = () => h.send({ type: 'notebook', op: 'saveAs', id, path: target });
  save();
  const pending = await h.next('pick');
  h.send({ type: 'notebook', op: 'text', id, handle: 0, text: 'newer' });
  h.result(pending, 0);
  assert.match((await h.next('notebook')).event.message, /changed during Save As/);
  assert.throws(() => readFileSync(target), { code: 'ENOENT' });
  save();
  const racing = await h.next('pick');
  writeFileSync(target, 'created externally');
  h.result(racing, 0);
  assert.match((await h.next('notebook')).event.message, /already exists/);
  assert.equal(readFileSync(target, 'utf8'), 'created externally');
  assert.equal(readFileSync(path, 'utf8'), 'original');
  await h.stop();
});

test('notebook show waits for placement, tracks visible groups, moves a live editor and preserves focus', async t => {
  const p = project(t);
  for (const file of ['a.gpnb', 'b.gpnb']) writeFileSync(join(p.root, file), JSON.stringify({
    cells: ['one', 'two'].map(text => ({ language: 'plaintext', text })),
  }));
  const h = await launch(t, p, extension, 'test/notebook-edit-fixture');
  const run = (...args) => h.send({ type: 'command', id: 'test.notebookColumns', args });
  const tabs = [{ id: 'text', kind: 'text', title: 'test.js', path: p.path }];
  const snapshot = (active, ...layout) => h.send({ type: 'tabs', active, tabs,
    groups: layout.map((indices, i) => ({ id: i + 1, indices, active: indices.at(-1) ?? -1 })),
  });
  function add({ id, path, viewType }) {
    tabs.push({ id: 'notebook:' + id, notebookId: id, kind: 'notebook', title: path, path, viewType });
  }
  snapshot(0, [0]);
  run('read', 'a.gpnb');
  assert.deepEqual(await h.message(), { tag: 'read', column: 0, selected: 0, active: 0, visible: [], group: 1, changes: [] });
  run('first', 'a.gpnb', 3, true, 1);
  const first = await h.next('notebook');
  assert.equal(first.event.op, 'opened');
  assert.equal(first.event.column, 2);
  assert.equal(first.event.preserveFocus, true);
  assert.equal(first.event.cell, 1);
  add(first.event);
  snapshot(0, [0], [], [1]);
  h.result(first);
  assert.deepEqual(await h.message(), { tag: 'first', column: 3, selected: 1, active: 0, visible: [3],
    group: 1, changes: [['visible', [3]]] });

  run('second', 'b.gpnb', -2, false);
  const second = await h.next('notebook');
  assert.equal(second.event.column, -2);
  add(second.event);
  snapshot(2, [0], [2], [1]);
  h.result(second);
  assert.deepEqual(await h.message(), { tag: 'second', column: 2, selected: 0, active: 2, visible: [2, 3],
    group: 2, changes: [['visible', [2, 3]], ['active', 2]] });

  run('again', 'a.gpnb', 4, true);
  const again = await h.next('notebook');
  assert.equal(again.event.id, first.event.id);
  assert.equal(again.event.op, 'reveal');
  assert.equal(again.event.column, 3);
  snapshot(2, [0], [2], [], [1]);
  h.result(again);
  assert.deepEqual(await h.message(), { tag: 'again', column: 4, selected: 1, active: 2,
    visible: [2, 4], group: 2, changes: [] });
  snapshot(0, [0], [2], [], [1]);
  run('select', 'a.gpnb');
  assert.deepEqual((await h.next('notebook')).event, { op: 'position', id: first.event.id, view: first.event.id, cell: 0, select: true, selections: [{ start: 0, end: 1 }] });
  assert.deepEqual((await h.next('notebook')).event, { op: 'position', id: first.event.id, view: first.event.id, cell: 1, select: false });
  assert.deepEqual(await h.message(), { tag: 'select', column: 4, selected: 0, active: 0,
    visible: [2, 4], group: 1, changes: [['active', 0]] });
  h.send({ type: 'command', id: 'test.notebookColumns', args: ['reveal', 'a.gpnb', null, 3, 1] });
  assert.deepEqual((await h.next('notebook')).event, { op: 'position', id: first.event.id, view: first.event.id, cell: 1, select: false, place: 3 });
  await h.message();
  h.send({ type: 'notebook', op: 'close', id: second.event.id });
  tabs.pop();
  snapshot(0, [0], [], [1]);
  run('after', 'a.gpnb');
  assert.deepEqual(await h.message(), { tag: 'after', column: 3, selected: 0, active: 0,
    visible: [3], group: 1, changes: [['visible', [4]]] });
  await h.stop();
});
