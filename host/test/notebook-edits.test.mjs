import assert from 'node:assert/strict';
import test from 'node:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { launch, project } from './helpers.mjs';

async function setup(t, multi = false) {
  const p = project(t);
  const h = await launch(t, p, '../examples/notebook-extension', 'test/notebook-edit-fixture');
  const source = JSON.stringify({ metadata: { old: true },
    cells: ['one', 'two', 'three'].map(text => ({ language: 'plaintext', text, metadata: { old: true } })) });
  async function open(name) {
    const path = join(p.root, name + '.gpnb');
    writeFileSync(path, source);
    h.send({ type: 'notebook', op: 'open', path });
    const { event } = await h.next('notebook');
    assert.equal(event.op, 'opened');
    return { id: event.id, path };
  }
  const other = multi && await open('other');
  const { path, id } = await open('active');
  h.send({ type: 'notebook', id, op: 'focus' });
  const run = mode => h.send({ type: 'command', id: 'test.notebookEdits', args: [mode] });
  return { h, id, path, source, run, other };
}

test('NotebookEdit submits original-index splices, updates live API objects and serializes binary outputs', async t => {
  const { h, id, path, source, run, other } = await setup(t, true);
  run('multi');
  const request = await h.next('notebookEdits');
  const [secondary, main] = request.edits;
  assert.equal(secondary.id, other.id);
  assert.deepEqual(secondary.splices, []);
  assert.deepEqual(main.before, [0, 1, 2]);
  assert.deepEqual(main.splices.map(s => [s.index, s.count, s.cells.map(c => c.handle)]), [[0, 1, [3]], [1, 0, [4]], [2, 1, []]]);
  assert.equal(readFileSync(path, 'utf8'), source);
  h.result(request, [0, 2]);
  const message = await h.message();
  assert.deepEqual(message, {
    applied: true, version: 1, dirty: true, cells: ['new heading', 'inserted 😀', 'two'], original: 2,
    metadata: { marker: true }, document: { title: 'replacement' },
    changes: [{ cells: 3, metadata: { title: 'replacement' }, changed: 1 }],
  });
  assert.equal(readFileSync(path, 'utf8'), source);
  h.send({ type: 'notebook', op: 'text', id, handle: 4, text: 'edited' });
  h.send({ type: 'notebook', op: 'save', id });
  assert.equal((await h.next('notebook')).event.revision, 2);
  const data = JSON.parse(readFileSync(path));
  assert.deepEqual(data.metadata, message.document);
  assert.equal(data.cells[1].text, 'edited');
  assert.equal(data.cells[1].outputs[0][0].base64, 'AP8=');
  assert.deepEqual(data.cells[2].metadata, message.metadata);
  h.send({ type: 'notebook', op: 'save', id: other.id });
  assert.equal((await h.next('notebook')).event.revision, 1);
  assert.equal(JSON.parse(readFileSync(other.path)).metadata.title, 'also edited');
  await h.stop();
});

test('invalid ranges, declined native transactions and overlapping edits leave the live notebook untouched', async t => {
  const { h, run } = await setup(t);
  for (const mode of ['invalid', 'overlap', 'rejected']) {
    run(mode);
    if (mode === 'rejected') h.result(await h.next('notebookEdits'), null, false);
    const message = await h.message();
    assert.equal(message.applied, false);
    assert.equal(message.version, 0);
    assert.equal(message.dirty, false);
    assert.deepEqual(message.cells, ['one', 'two', 'three']);
  }
  await h.stop();
});

test('cells come before a text in one of them, and both are one edit', async t => {
  const { h, run } = await setup(t);
  run('mixed');
  const start = await h.next('editGroup');
  assert.equal(start.op, 'open');
  const cells = await h.next('notebookEdits');
  h.result(cells, [0]);
  const change = await h.next('workspaceEdit', 'edit');
  assert.deepEqual((change.virtualChanges ?? [change]).map(item => item.text), ['with a texttwo']);
  h.result(change);
  assert.equal((await h.message()).applied, true);
  // Each part says that it is one.
  const steps = [];
  while (steps.at(-1) !== 'close') {
    const { op, group } = await h.next('editGroup');
    steps.push(op === 'part' && !group ? 'rest' : op);
    if (group) assert.equal(group, start.group);
  }
  assert.deepEqual(steps, ['part', 'rest', 'part', 'rest', 'close']);
  await h.stop();
});

test('notebook edits awaiting confirmation reject a newer user revision', async t => {
  const { h, run, id } = await setup(t);
  run('confirm');
  const prompt = await h.next('pick');
  h.send({ type: 'notebook', op: 'text', id, handle: 1, text: 'newer' });
  h.result(prompt, 1);
  const message = await h.message();
  assert.equal(message.applied, false);
  assert.deepEqual(message.cells, ['one', 'newer', 'three']);
  await h.stop();
});

test('an obsolete native acknowledgement cannot replace newly edited cells', async t => {
  const { h, run, id } = await setup(t);
  run();
  const pending = await h.next('notebookEdits');
  h.send({ type: 'notebook', op: 'text', id, handle: 0, text: 'keep my change' });
  h.result(pending, [0]);
  const message = await h.message();
  assert.equal(message.applied, false);
  assert.deepEqual(message.cells, ['keep my change', 'two', 'three']);
  await h.stop();
});
