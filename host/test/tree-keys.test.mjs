import assert from 'node:assert/strict';
import test from 'node:test';
import { resolve } from 'node:path';
import { launch, project } from './helpers.mjs';
import { extendSelection, selectAll, topOf } from '../src/tree-selection.mjs';
import { withClick } from '../src/click-options.mjs';

async function fixture(t) {
  const h = await launch(t, project(t), resolve('test/tree-keys-fixture'));
  const id = 'keys.list';
  let tree, serial = 0;
  const next = async (count = tree.rows.length) => {
    for (;;) {
      const event = await h.next('tree');
      if (event.tree.rows.length === count) return tree = event.tree;
    }
  };
  const act = (action, label, more) => h.send({
    type: 'treeAction', id, action, version: tree.version, serial: ++serial,
    handle: tree.rows.find(row => row.label === label)?.handle, ...more,
  });
  const log = () => { h.command('keys.log'); return h.message(); };
  const names = () => {
    const name = handle => tree.rows.find(row => row.handle === handle)?.label;
    return [name(tree.focused), tree.selection.map(name)];
  };
  h.command(id + '.focus');
  for (;;) {
    const event = await h.next('tree');
    if (event.tree.rows.length) { tree = event.tree; break; }
  }
  return { h, next, act, log, names, tree: () => tree };
}

test('keys move the focus, open and close rows without choosing them', async t => {
  const { h, next, act, log, names, tree } = await fixture(t);
  assert.ok(tree().many);
  act('focus', 'animals');
  act('fold', 'animals', { open: true });
  assert.deepEqual((await next(7)).rows.map(row => [row.label, row.depth]),
    [['animals', 0], ['birds', 1], ['robin', 2], ['wren', 2], ['cat', 1], ['notes', 0], ['plants', 0]]);
  assert.deepEqual(names(), ['animals', []]);
  assert.equal(tree().serial, 2);
  act('fold', 'animals', { open: true });
  act('focus', 'wren');
  assert.deepEqual(await log(), ['+animals']);
  // Closing everything leaves the focus on a row that is still there.
  act('collapseAll');
  await next(3);
  assert.deepEqual(names(), ['animals', []]);
  act('fold', 'animals', { open: true });
  await next(5);
  assert.deepEqual(await log(), ['-animals', '-birds', '+animals']);
  act('fold', 'birds', { open: true });
  await next(7);
  act('collapseDeep', 'animals');
  await next(3);
  assert.deepEqual(names(), ['animals', ['animals']]);
  await h.stop();
});

test('a click with Alt takes the rows inside that were open before', async t => {
  const { h, next, act, log } = await fixture(t);
  act('toggle', 'animals', { all: true });
  await next(7);
  act('toggle', 'animals', { all: true });
  await next(3);
  assert.deepEqual(await log(), ['=animals', '+animals', '-animals', '-birds']);
  // The row alone leaves the others as they are.
  act('toggle', 'animals');
  await next(5);
  act('toggle', 'animals');
  await next(3);
  act('open', 'animals', { all: true });
  await next(7);
  assert.deepEqual(await log(), ['+animals', '-animals', '+animals', '+birds']);
  await h.stop();
});

test('a command that opens a file learns how someone clicked', () => {
  const file = { scheme: 'file', path: '/a.txt' };
  const how = { preserveFocus: true, pinned: true, side: false };
  assert.deepEqual(withClick({ id: '_workbench.open', arguments: [file] }, how),
    [file, [undefined, { preserveFocus: true, pinned: true }]]);
  // What the extension wants comes first, but Alt opens a group beside.
  assert.deepEqual(withClick({ id: '_workbench.open', arguments: [file, [1, { preserveFocus: false }], 'A'] }, { ...how, side: true }),
    [file, [-2, { preserveFocus: false, pinned: true }], 'A']);
  assert.deepEqual(withClick({ id: '_workbench.diff', arguments: [file, file, 'A', { position: 2, preview: true }] }, how)[3],
    [2, { preserveFocus: true, pinned: true, position: 2, preview: true }]);
  assert.deepEqual(withClick({ id: 'other', arguments: [file] }, how), [file]);
});

test('keys select one row after the other, everything around them, and nothing', async t => {
  const { h, next, act, log, names, tree } = await fixture(t);
  act('fold', 'animals', { open: true });
  await next(7);
  act('focus', 'robin');
  for (const [label, chosen] of [['wren', ['wren']], ['cat', ['wren', 'cat']], ['wren', ['wren']]]) {
    act('focus', label, { extend: true });
    await next();
    assert.deepEqual(names(), [label, chosen]);
  }
  act('selectAll');
  await next();
  assert.deepEqual(names()[1], ['robin', 'wren']);
  act('selectAll');
  await next();
  assert.deepEqual(names()[1], ['birds', 'robin', 'wren']);
  act('clear');
  await next();
  assert.deepEqual(names(), ['wren', []]);
  await log();
  // A double click opens what one click only chooses.
  act('open', 'notes', { run: false, expand: false });
  await next();
  act('open', 'plants', { run: false, expand: false });
  await next();
  assert.deepEqual(names(), ['plants', ['plants']]);
  assert.deepEqual(await log(), ['=notes', '=plants']);
  act('open', 'notes');
  await next();
  assert.deepEqual(await log(), ['=notes', '!notes']);
  // The answer tells which key it belongs to, also after a refresh.
  h.command('keys.refresh');
  act('focus', 'cat');
  const { serial } = await next();
  assert.ok(serial <= 12 && tree().rows.length === 7);
  await h.stop();
});

test('rows are found by their depth', () => {
  const rows = [['a', 0], ['b', 1], ['c', 2], ['d', 1], ['e', 0]].map(([handle, depth]) => ({ handle, depth }));
  const all = (focused, ...selection) => selectAll({ rows, focused, selection }).join('');
  assert.equal(all('c'), 'c');
  assert.equal(all('c', 'c'), 'bc');
  assert.equal(all('b'), 'bcd');
  assert.equal(all('b', 'b', 'c', 'd'), 'abcd');
  assert.equal(all('e'), 'abcde');
  assert.equal(all(undefined), 'abcde');
  assert.equal(topOf(rows, 'c'), 'a');
  assert.equal(topOf(rows, 'e'), 'e');
  assert.equal(topOf(rows), undefined);
  assert.deepEqual(extendSelection({ focused: 'b', selection: [] }, 'b'), {});
});
