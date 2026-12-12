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
  send('open', { path });
  const reopened = await next('opened');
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
