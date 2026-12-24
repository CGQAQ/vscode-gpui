import assert from 'node:assert/strict';
import test from 'node:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { launch, project } from './helpers.mjs';
import { moves, splices } from '../src/cell-order.mjs';

const output = text => [{ mime: 'text/plain', base64: Buffer.from(text).toString('base64') }];

async function open(t) {
  const p = project(t);
  const h = await launch(t, p, '../examples/notebook-extension', 'test/notebook-cells-fixture');
  const path = join(p.root, 'cells.gpnb');
  const cells = [
    { language: 'markdown', text: '# Title' },
    { language: 'plaintext', text: 'one', metadata: { tag: 1 }, outputs: [output('ONE')], order: 7 },
    { language: 'plaintext', text: 'two\r\nlines' },
  ];
  writeFileSync(path, JSON.stringify({ cells }));
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { id } } = await h.next('notebook');
  const send = (op, args = {}) => h.send({ type: 'notebook', id, op, ...args });
  send('focus');
  const inspect = async () => {
    h.send({ type: 'command', id: 'test.cells' });
    return h.message();
  };
  await inspect();
  const cell = (handle, text, fields = {}) => ({ handle, text, markup: false, language: 'plaintext', ...fields });
  return { h, id, path, send, inspect, cell };
}

test('changes to a list are splices of the old one or single moves', () => {
  assert.deepEqual(splices([0, 1, 2, 3], [0, 2, 4]), [[1, 1, []], [3, 1, [4]]]);
  assert.deepEqual(splices([0, 1], [5, 0, 1, 6, 7]), [[0, 0, [5]], [2, 0, [6, 7]]]);
  assert.deepEqual(splices([], [1]), [[0, 0, [1]]]);
  assert.throws(() => splices([0, 1], [1, 0, 2]));
  const steps = (before, after) => moves(before, after).map(({ index, newIdx }) => [index, newIdx]);
  assert.deepEqual(steps(['a', 'b', 'c'], ['a', 'c', 'b']), [[2, 1]]);
  assert.deepEqual(steps(['a', 'b', 'c'], ['b', 'c', 'a']), [[1, 0], [2, 1]]);
  assert.deepEqual(steps(['a', 'b'], ['a', 'b']), []);
});

test('moved, removed and restored cells keep their outputs, metadata and identity', async t => {
  const { h, path, send, inspect, cell } = await open(t);
  send('arrange', { order: [0, 2, 1], cells: [] });
  let state = await inspect();
  assert.deepEqual(state.cells.map(c => c[5]), [0, 2, 1]);
  assert.deepEqual(state.seen, [[2, ['two\r\nlines'], []], [1, [], ['two\r\nlines']]]);
  assert.equal(state.dirty, true);
  send('arrange', { order: [0, 2], cells: [] });
  await inspect();
  send('arrange', { order: [0, 1, 2], cells: [cell(1, 'one more', { from: 1 })] });
  const shown = (await h.next('notebook')).event;
  assert.deepEqual([shown.op, shown.handle, shown.output, shown.dirty], ['output', 1, 'ONE', false]);
  state = await inspect();
  assert.deepEqual(state.seen, [[1, [], ['one more']]]);
  assert.deepEqual(state.cells[1].slice(0, 5), ['one more', 2, 'plaintext', ['ONE'], 1]);
  assert.equal(state.cells[2][0], 'two\r\nlines');
  send('save');
  assert.equal((await h.next('notebook')).event.op, 'saved');
  const saved = JSON.parse(readFileSync(path));
  assert.deepEqual(saved.cells.map(c => c.text), ['# Title', 'one more', 'two\r\nlines']);
  assert.deepEqual(saved.cells[1].metadata, { tag: 1 });
  await h.stop();
});

test('copies leave metadata behind and a cell of another kind takes everything over', async t => {
  const { h, send, inspect, cell } = await open(t);
  send('copy', { handles: [1, 2] });
  send('arrange', { order: [0, 1, 2, 3, 4], cells: [cell(3, 'one', { copy: 0 }), cell(4, 'two\nlines', { copy: 1 })] });
  assert.equal((await h.next('notebook')).event.handle, 3);
  let state = await inspect();
  assert.deepEqual(state.cells.slice(3).map(c => c.slice(0, 5)),
    [['one', 2, 'plaintext', ['ONE'], null], ['two\r\nlines', 2, 'plaintext', [], null]]);
  send('arrange', { order: [0, 5, 2, 3, 4], cells: [cell(5, 'one', { from: 1, replaces: true, markup: true, language: 'markdown' })] });
  state = await inspect();
  assert.deepEqual(state.cells[1].slice(0, 5), ['one', 1, 'markdown', ['ONE'], 1]);
  assert.deepEqual(state.seen, [[1, ['one'], ['one']]]);
  await h.stop();
});

test('a notebook is clean again once undo brought back what its file has', async t => {
  const { h, send, inspect } = await open(t);
  const dirty = async () => (await inspect()).dirty;
  send('text', { handle: 1, text: 'one more' });
  assert.equal(await dirty(), true);
  send('text', { handle: 1, text: 'one' });
  send('clean', { revision: 1 });
  assert.equal(await dirty(), true, 'an older state says nothing about this one');
  send('clean', { revision: 2 });
  assert.equal(await dirty(), false);
  // Nothing brings the outputs back.
  send('clearOutputs', { handles: [1] });
  assert.equal((await h.next('notebook')).event.dirty, true);
  send('text', { handle: 1, text: 'one more' });
  send('text', { handle: 1, text: 'one' });
  for (const revision of [4, 5, 6]) send('clean', { revision });
  assert.equal(await dirty(), true);
  send('save');
  assert.equal((await h.next('notebook')).event.op, 'saved');
  assert.equal(await dirty(), false);
  await h.stop();
});

test('clearing outputs also forgets how a cell ran, and a cell can change its language', async t => {
  const { h, send, inspect } = await open(t);
  send('clearOutputs', { handles: [0, 1, 2] });
  const { event } = await h.next('notebook');
  assert.deepEqual([event.handle, event.output, event.dirty], [1, '', true]);
  send('language', { handle: 2, language: 'json' });
  const state = await inspect();
  assert.deepEqual(state.cells.map(c => [c[2], c[3].length]), [['markdown', 0], ['plaintext', 0], ['json', 0]]);
  assert.equal(state.dirty, true);
  await h.stop();
});

test('conditions know where the keyboard is and how a cell looks', async t => {
  const { h, send } = await open(t);
  const enabled = async wanted => {
    for (;;) {
      const { bindings } = await h.next('menus');
      // Without a selection the four places of the keyboard are every fourth bit.
      // The window looks at the keyboard itself, too, for keys in `open`.
      const states = bindings.map(({ enabled, open = [] }) => open.reduce((all, [mask]) => all | mask, enabled));
      const found = states.map(mask => [0, 4, 8, 12].map(bit => mask >>> bit & 1).join(''));
      if (JSON.stringify(found) === JSON.stringify(wanted)) return;
    }
  };
  send('select', { selections: [{ start: 1, end: 2 }] });
  await enabled(['0001', '1000', '0000', '0000']);
  send('look', { handle: 1, editing: false, input: true, output: false, lines: 'on' });
  await enabled(['0001', '1000', '1111', '0000']);
  send('look', { handle: 0, editing: true, input: false, output: false, lines: 'inherit' });
  send('select', { selections: [{ start: 0, end: 1 }] });
  await enabled(['0001', '1000', '0000', '1111']);
  await h.stop();
});
