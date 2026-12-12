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
  send('insert', { index: 1, handle: 3, language: 'plaintext', markup: false });
  send('remove', { handle: 2 });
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
    [item('image/jpeg', Buffer.alloc(1024 * 1024 + 1))],
    [item('text/markdown', 'a'.repeat(16385))],
  ];
  writeFileSync(path, JSON.stringify({ cells: [{ language: 'plaintext', text: '', outputs }] }));
  const h = await launch(t, p, extension);
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { cells, id } } = await h.next('notebook');
  assert.deepEqual(cells[0].previews, [
    { text: 'intro' }, { text: 'fallback', mime: png.mime, data: png.base64 },
    { text: '[text/markdown]', mime: markdown.mime, data: markdown.base64 },
    { text: '[text/html]' }, { text: '[image/svg+xml]' }, { text: '[image/jpeg]' }, { text: '[text/markdown]' },
  ]);
  h.send({ type: 'notebook', op: 'run', id, handle: 0 });
  let update = (await h.next('notebook')).event;
  assert.deepEqual(update.previews, cells[0].previews);
  while (update.running) update = (await h.next('notebook')).event;
  assert.equal(update.previews, undefined);
  await h.stop();
});

test('Notebook preview budgets apply across cells without dropping subsequent text', async t => {
  const p = project(t);
  const path = join(p.root, 'budget.gpnb');
  const image = [{ mime: 'image/jpeg', base64: Buffer.alloc(1024 * 1024).toString('base64') }];
  const caption = [{ mime: 'text/plain', base64: Buffer.from('caption').toString('base64') }];
  const cells = [
    { language: 'plaintext', text: '', outputs: [image, ...Array(34).fill(caption)] },
    { language: 'plaintext', text: '', outputs: Array(3).fill(image) },
    { language: 'plaintext', text: '', outputs: [image, caption] },
  ];
  writeFileSync(path, JSON.stringify({ cells }));
  const h = await launch(t, p, extension);
  h.send({ type: 'notebook', op: 'open', path });
  const { event } = await h.next('notebook');
  assert.equal(event.cells[0].previews.length, 33);
  assert.equal(event.cells[0].previews.at(-1).text, 'caption\ncaption\ncaption');
  assert.equal(event.cells[1].previews.length, 3);
  assert.equal(event.cells[2].previews, undefined);
  assert.equal(event.cells[2].output, '[image/jpeg]\ncaption');
  await h.stop();
});
