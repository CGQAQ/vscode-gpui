import assert from 'node:assert/strict';
import test from 'node:test';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { launch, project } from './helpers.mjs';

async function setup(t, texts = [['plaintext', 'a'], ['plaintext', 'b']]) {
  const p = project(t);
  const h = await launch(t, p, '../examples/notebook-extension', 'test/notebook-edit-fixture');
  for (const name of ['one', 'two']) {
    const cells = texts.map(([language, text]) => ({ language, text }));
    writeFileSync(join(p.root, name + '.gpnb'), JSON.stringify({ cells }));
  }
  const open = async name => {
    h.send({ type: 'notebook', op: 'open', path: join(p.root, name + '.gpnb') });
    const { event } = await h.next('notebook');
    assert.equal(event.op, 'opened');
    h.send({ type: 'notebook', id: event.id, op: 'focus' });
    return event.id;
  };
  const run = (mode, name = 'one') => h.send({ type: 'command', id: 'test.notebookRuns', args: [mode, name] });
  return { h, open, run };
}

/** The next message about a notebook of a kind. */
async function next(h, op) {
  for (;;) {
    const message = await h.next('notebook');
    if (message.event.op === op) return message;
  }
}

test('a command that starts cells ends when they ran', async t => {
  const { h, open, run } = await setup(t);
  const id = await open('one');
  run('kernel');
  assert.deepEqual(await h.message(), { selected: 1 });
  run('runAll');
  const request = await h.next('nativeCommand');
  assert.equal(request.id, 'notebook.execute');
  h.send({ type: 'notebook', op: 'run', id, handles: [0, 1] });
  h.result(request, null);
  assert.deepEqual(await h.message(), { outputs: ['A', 'B'], success: [true, true] });
  await h.stop();
});

test('all cells of the notebook with an address run, also behind another one', async t => {
  const { h, open, run } = await setup(t);
  await open('one');
  run('kernel');
  await h.message();
  await open('two');
  run('runThere');
  assert.deepEqual(await h.message(), { outputs: ['A', 'B'], success: [true, true] });
  assert.ok(!h.pendingTypes().includes('nativeCommand'));
  await h.stop();
});

test('a kernel leaves out cells in a language that it does not have', async t => {
  const { h, open, run } = await setup(t);
  await open('one');
  run('kernel');
  await h.message();
  run('otherLanguage');
  await h.message();
  run('runThere');
  assert.deepEqual(await h.message(), { outputs: [null, null], success: [null, null] });
  assert.ok(!h.pendingTypes().includes('pick'));
  await h.stop();
});

test('a notebook with cells in several languages has a kernel that knows one of them', async t => {
  const { h, open, run } = await setup(t, [['plaintext', 'a'], ['shellscript', 'b']]);
  await open('one');
  run('kernel');
  await h.message();
  run('runThere');
  assert.deepEqual(await h.message(), { outputs: ['A', null], success: [true, null] });
  assert.ok(!h.pendingTypes().includes('pick'));
  await h.stop();
});

test('cells can come and go while others run, and a cell that goes is stopped', async t => {
  const { h, open, run } = await setup(t);
  await open('one');
  run('kernel');
  await h.message();
  run('startLong');
  assert.deepEqual(await h.message(), { running: 0 });
  run('insert');
  const added = await h.next('notebookEdits');
  assert.deepEqual(added.edits[0].splices.map(s => [s.index, s.count]), [[2, 0]]);
  h.result(added, [0]);
  assert.deepEqual(await h.message(), { applied: true, cells: ['a', 'b', 'new'], stopped: false });
  run('remove');
  h.result(await h.next('notebookEdits'), [0]);
  assert.deepEqual(await h.message(), { applied: true, cells: ['b', 'new'], stopped: true });
  await h.stop();
});

test('a notebook that changes without an editor opens behind the others', async t => {
  const { h, open, run } = await setup(t);
  await open('one');
  run('language', 'two');
  assert.deepEqual(await h.message(), { language: 'markdown', dirty: true });
  const opened = await next(h, 'opened'), { event } = opened;
  h.result(opened);
  assert.match(event.path, /two\.gpnb$/);
  assert.equal(event.background, true);
  assert.equal(event.preserveFocus, true);
  assert.equal(event.dirty, true);
  assert.equal(event.cells[0].language, 'markdown');
  await h.stop();
});
