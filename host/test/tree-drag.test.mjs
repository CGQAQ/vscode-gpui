import assert from 'node:assert/strict';
import test from 'node:test';
import { writeFileSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import { fileUri, project, launch } from './helpers.mjs';

async function fixture(t) {
  const p = project(t);
  const h = await launch(t, p, resolve('test/tree-drag-fixture'));
  async function next(id, filter = () => true) {
    for (;;) {
      const { tree } = await h.next('tree');
      if (tree.id === id && tree.rows.length && filter(tree)) return tree;
    }
  }
  function open(id) {
    h.command(id + '.focus');
    return next(id);
  }
  function act(tree, action, operation, row) {
    h.send({ type: 'treeAction', action, operation, id: tree.id, version: tree.version, handle: tree.rows[row]?.handle });
  }
  const source = await open('demo.Drag');
  return { ...p, h, next, open, act, source };
}

test('Tree drags preserve provider and DataTransferItem identity, support row/root and leave click commands intact', async t => {
  const { h, next, act, source } = await fixture(t);
  assert.deepEqual(source.dragTypes, ['application/vnd.code.tree.demo.drag', 'text/plain']);
  assert.deepEqual(source.dropTypes, [...source.dragTypes, 'files']);
  let tree = source;
  for (const [index, place] of ['target', 'root'].entries()) {
    const operation = 'drag' + index;
    act(tree, 'drag', operation, 0);
    act(tree, 'drop', operation, index ? undefined : 1);
    act(tree, 'dragEnd', operation);
    assert.deepEqual(await h.message(), {
      place, same: true, drags: index + 1, opened: 0, text: JSON.stringify([{ id: 'source', label: 'source' }]),
    });
    tree = await next(tree.id, current => current.rows[1].label === 'Dropped on ' + place);
  }
  act(tree, 'open', undefined, 0);
  assert.deepEqual(await h.message(), { source: true, opened: 1 });
  await h.stop();
});

test('Tree drops use the automatic tree MIME when the controller adds no custom data', async t => {
  const { h, act, source } = await fixture(t);
  act(source, 'drag', 'auto', 3);
  act(source, 'drop', 'auto', 1);
  const drop = await h.message();
  assert.deepEqual(JSON.parse(drop.text), { id: source.id, itemHandles: [source.rows[3].handle] });
  assert.equal(drop.same, false);
  await h.stop();
});

test('Cross-tree drops expose only matching MIME types including a resource URI', async t => {
  const { root, h, open, act, source } = await fixture(t);
  const reject = await open('demo.Reject');
  const receive = await open('demo.Receive');
  act(source, 'drag', 'mismatch', 4);
  act(reject, 'drop', 'mismatch', 1);
  act(receive, 'drop', 'mismatch', 1);
  act(source, 'drag', 'accepted', 4);
  act(receive, 'drop', 'accepted', 1);
  const { id, target, data } = await h.message();
  assert.equal(id, receive.id);
  assert.equal(target, 'target');
  assert.deepEqual(Object.fromEntries(data), {
    'text/uri-list': fileUri(join(root, 'private.txt')), 'text/plain': 'private',
  });
  await h.stop();
});

test('A claimed drop awaits async handleDrag once and ignores duplicate drops and dragEnd', async t => {
  const { h, act, source } = await fixture(t);
  act(source, 'drag', 'slow', 2);
  assert.equal(await h.message(), 'waiting');
  act(source, 'drop', 'slow', 1);
  act(source, 'drop', 'slow');
  act(source, 'dragEnd', 'slow');
  h.command('demo.release');
  const drop = await h.message();
  assert.equal(drop.place, 'target');
  assert.equal(drop.drags, 1);
  assert.equal(drop.same, true);
  await h.stop();
});

test('Cancellation, stale targets, refresh and disposal retire outstanding tree drag operations', async t => {
  const { h, act, next, source } = await fixture(t);
  let tree = source;
  for (const reason of ['dragEnd', 'missing', 'refresh', 'dispose']) {
    act(tree, 'drag', reason, 2);
    assert.equal(await h.message(), 'waiting');
    if (reason === 'missing') {
      h.send({ type: 'treeAction', action: 'drop', id: tree.id, version: tree.version,
        operation: reason, handle: 'invalid' });
    } else if (reason === 'dispose') h.command('demo.dispose');
    else act(tree, reason, reason);
    assert.equal(await h.message(), 'cancelled');
    act(tree, 'drop', reason, 1);
    if (reason === 'refresh') {
      tree = await next(tree.id, item => item.version !== tree.version);
      act(source, 'drag', 'old', 0);
      act(tree, 'drop', 'old', 1);
    }
  }
  assert.equal((await h.next('disposeTree')).id, tree.id);
  await h.stop();
});

test('dragging a selected row snapshots all selected elements and resource URIs', async t => {
  const { root, h, open, act, next, source } = await fixture(t);
  const toggle = async index => {
    h.send({ type: 'treeAction', action: 'open', id: source.id, handle: source.rows[index].handle, toggle: true });
    return next(source.id);
  };
  await toggle(0);
  const tree = await toggle(3);
  act(tree, 'drag', 'many', 3);
  await toggle(3);
  act(tree, 'drop', 'many', 1);
  const drop = await h.message();
  assert.equal(drop.same, true);
  assert.equal(drop.opened, 0);
  assert.deepEqual(JSON.parse(drop.text).map(item => item.id), ['source', 'automatic']);
  await next(source.id, current => current.rows[1].label === 'Dropped on target');
  const selected = await toggle(3);
  const receive = await open('demo.Receive');
  act(selected, 'drag', 'files', 0);
  act(receive, 'drop', 'files', 1);
  assert.equal(Object.fromEntries((await h.message()).data)['text/uri-list'],
    ['source', 'automatic'].map(name => fileUri(join(root, name + '.txt'))).join('\r\n'));
  act(selected, 'drag', 'other', 1);
  act(receive, 'drop', 'other', 1);
  assert.equal(Object.fromEntries((await h.message()).data)['text/uri-list'], fileUri(join(root, 'target.txt')));
  await h.stop();
});

function dropFiles(h, tree, paths, row, inside) {
  h.send({ type: 'treeAction', action: 'dropFiles', id: tree.id, version: tree.version,
    handle: tree.rows[row]?.handle, paths, inside });
}

test('OS drops deliver only declared items, preserve file order and support row and root targets', async t => {
  const { root, h, next, open, source } = await fixture(t);
  const a = join(root, 'tree file.txt');
  const b = join(root, 'other.txt');
  const c = join(root, 'opaque.bin');
  writeFileSync(a, 'tree file α');
  writeFileSync(b, 'B');
  writeFileSync(c, 'C');
  const reject = await open('demo.Reject');
  dropFiles(h, reject, [a]);
  dropFiles(h, { ...source, version: source.version + 1 }, [a]);
  dropFiles(h, source, ['relative.txt']);
  dropFiles(h, source, [a, b, a, c], 1);
  assert.deepEqual(await h.message(), { place: 'target', files: [
    { name: 'tree file.txt', type: 'text/plain', text: 'tree file α' },
    { name: 'other.txt', type: 'text/plain', text: 'B' },
    { name: 'opaque.bin', type: 'application/octet-stream', text: 'C' },
  ] });
  const refreshed = await next(source.id, tree => tree.rows[1].label === 'File on target');
  dropFiles(h, refreshed, [b]);
  assert.deepEqual(await h.message(), { place: 'root', files: [{ name: 'other.txt', type: 'text/plain', text: 'B' }] });
  const receive = await open('demo.Receive');
  dropFiles(h, receive, [c]);
  assert.deepEqual((await h.message()).data, [['text/uri-list', fileUri(c)]]);
  // Files of the app itself are only addresses, also for types of texts.
  dropFiles(h, source, [a], 1, true);
  dropFiles(h, receive, [a, b], 1, true);
  const inside = await h.message();
  assert.deepEqual([inside.target, inside.data], ['target', [['text/uri-list', [a, b].map(fileUri).join('\r\n')]]]);
  await h.stop();
});

test('tree file contents expire at drop completion and changed files cannot be resolved', async t => {
  const { root, h, source } = await fixture(t);
  const delayed = join(root, 'delayed.txt');
  const slow = join(root, 'slow.txt');
  writeFileSync(delayed, 'original');
  writeFileSync(slow, 'original');
  dropFiles(h, source, [delayed]);
  assert.equal(await h.message(), 'stored');
  dropFiles(h, source, [slow]);
  assert.equal(await h.message(), 'received');
  h.command('demo.delayed');
  assert.match(await h.message(), /expired tree drop file/);
  writeFileSync(slow, 'changed since drag');
  h.command('demo.release');
  assert.match((await h.message()).files[0].error, /Transferred file changed/);
  await h.stop(/Error: (Unknown or expired tree drop file|Transferred file changed)/g);
});

test('failed tree reveals produce a local extension diagnostic', async t => {
  const { h } = await fixture(t);
  h.command('demo.missing');
  assert.match(await h.message(), /Cannot resolve tree item/);
  assert.match(await h.stop(), /Cannot resolve a tree node for extension local.tree-drag-fixture/);
});

test('title, message and badge changes preserve row handles and the current drag generation', async t => {
  const { h, next, source } = await fixture(t);
  for (const enabled of [true, false]) {
    h.send({ type: 'command', id: 'demo.status', args: [enabled] });
    const expected = enabled ? ['Incoming', 'Local', 3, 'Drop a file'] : ['Drag', undefined, undefined, undefined];
    const tree = await next(source.id, item => isDeepStrictEqual(
      [item.title, item.description, item.badge?.value, item.message?.[0].plain], expected));
    assert.equal(tree.version, source.version);
    assert.deepEqual(tree.rows, source.rows);
  }
  await h.stop();
});
