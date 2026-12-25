import assert from 'node:assert/strict';
import test from 'node:test';
import { resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

async function fixture(t) {
  const h = await launch(t, project(t), resolve('test/tree-selection-fixture'));
  const id = 'multi.list';
  const next = async (match = () => true) => {
    for (;;) {
      const event = await h.next('tree');
      if (event.tree.rows.length && match(event)) return event.tree;
    }
  };
  const click = (tree, index, modifiers = {}) => {
    h.send({ type: 'treeAction', id, action: 'open', version: tree.version, handle: tree.rows[index].handle, ...modifiers });
    return next();
  };
  const invoke = (tree, name, index) => h.send({
    type: 'treeAction', id, action: 'menu', token: tree.token,
    command: 'multi.' + name, handle: tree.rows[index]?.handle,
  });
  h.command(id + '.focus');
  return { h, tree: await next(), click, invoke, next };
}

const toggle = { toggle: true }, range = { range: true };
const context = (tree, index) => tree.actions[tree.rows[index].menu].context.map(action => action.id);

test('multi-select trees resize a range around the anchor and report original elements without opening rows', async t => {
  const { h, tree, click, invoke } = await fixture(t);
  const a = await click(tree, 0);
  const ac = await click(a, 2, toggle);
  assert.ok(ac.actions[0].context.some(action => action.id === 'multi.pair'));
  const acd = await click(ac, 3, range);
  assert.deepEqual(acd.selection, [0, 2, 3].map(i => tree.rows[i].handle));
  assert.ok(!acd.actions[0].context.some(action => action.id === 'multi.pair'));
  invoke(acd, 'inspect', 2);
  assert.deepEqual(await h.message(), ['inspect', 'C', 'ACD', 'ACD', 3, 1]);
  const shrunk = await click(acd, 2, range);
  const reverse = await click(shrunk, 1, { range: true, toggle: true });
  const removed = await click(reverse, 1, toggle);
  invoke(removed, 'focused');
  assert.deepEqual(await h.message(), ['focused', 'B', 'AC', 'AC', 6, 1]);
  const only = await click(removed, 0, toggle);
  const empty = await click(only, 2, toggle);
  assert.deepEqual(empty.selection, []);
  h.command('multi.log');
  assert.deepEqual(await h.message(), ['A', 'AC', 'ACD', 'AC', 'ABC', 'AC', 'C', '']);
  await h.stop();
});

test('rows that a search hides are not selected with others', async t => {
  const { h, tree, click, next } = await fixture(t);
  const handles = (...rows) => rows.map(i => tree.rows[i].handle);
  const a = await click(tree, 0);
  const wide = await click(a, 3, { ...range, hidden: handles(1) });
  assert.deepEqual(wide.selection, handles(0, 2, 3));
  // The row where the selection began is hidden now. The focused one counts.
  const rest = await click(wide, 2, { ...range, hidden: handles(0) });
  assert.deepEqual(rest.selection, handles(2, 3));
  h.send({ type: 'treeAction', id: rest.id, action: 'selectAll', version: rest.version, hidden: handles(0, 3) });
  assert.deepEqual((await next()).selection, handles(1, 2));
  await h.stop();
});

test('context menus intersect heterogeneous rows, ignore stale selections and forward arguments only for members', async t => {
  const { h, tree, click, invoke } = await fixture(t);
  const a = await click(tree, 0);
  const ad = await click(a, 3, toggle);
  assert.deepEqual(context(ad, 0), ['multi.inspect', 'multi.save']);
  assert.deepEqual(context(ad, 3), context(ad, 0));
  assert.equal(ad.actions[ad.rows[0].menu].context[1].enabled, 0);
  assert.ok(context(ad, 1).includes('multi.file'));
  invoke(a, 'inspect', 0);
  invoke(ad, 'save', 0);
  invoke(ad, 'file', 0);
  invoke(ad, 'file', 1);
  assert.deepEqual(await h.message(), ['file', 'B', null, 'AD', 2, 1]);
  invoke(ad, 'inline', 0);
  assert.deepEqual(await h.message(), ['inline', 'A', 'AD', 'AD', 2, 1]);
  invoke(ad, 'pair');
  assert.deepEqual(await h.message(), ['pair', 'D', 'AD', 'AD', 2, 1]);
  const b = await click(ad, 1);
  invoke(b, 'inspect', 1);
  assert.deepEqual(await h.message(), ['inspect', 'B', null, 'B', 3, 2]);
  await h.stop();
});

test('refresh removes stale handles and reveal replaces the multi-selection', async t => {
  const { h, tree, click, invoke, next } = await fixture(t);
  const a = await click(tree, 0);
  const acd = await click(await click(a, 2, toggle), 3, range);
  h.command('multi.remove');
  const ac = await next(event => event.tree.rows.length === 3);
  assert.deepEqual(ac.selection, [acd.rows[0].handle, acd.rows[2].handle]);
  // The provider reused these identifiers. Reject stale row input and menus.
  h.send({ type: 'treeAction', action: 'open', id: acd.id, version: acd.version, handle: acd.rows[1].handle });
  invoke(acd, 'inspect', 2);
  invoke(ac, 'inspect', 0);
  assert.deepEqual(await h.message(), ['inspect', 'A', 'AC', 'AC', 4, 1]);
  h.command('multi.reveal');
  const b = await next(event => event.reveal);
  assert.deepEqual(b.selection, [b.rows[1].handle]);
  invoke(b, 'focused');
  assert.deepEqual(await h.message(), ['focused', 'B', null, 'B', 5, 1]);
  await h.stop();
});
