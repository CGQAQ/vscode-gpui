import assert from 'node:assert/strict';
import test from 'node:test';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { launch, project } from './helpers.mjs';

async function open(t) {
  const p = project(t);
  const h = await launch(t, p, '../examples/notebook-extension', 'test/notebook-edit-fixture');
  const path = join(p.root, 'multi.gpnb');
  writeFileSync(path, JSON.stringify({
    cells: ['heading', 'one', 'two', 'three', 'four'].map((text, i) =>
      ({ language: i ? 'plaintext' : 'markdown', text })),
  }));
  const inspect = (tag, selections = []) => h.send({ type: 'command', id: 'test.notebookSelections', args: [tag, selections] });
  const initial = [[3, 5], [0, 2]];
  inspect('show', initial);
  const shown = await h.next('notebook');
  const { id } = shown.event;
  assert.deepEqual(shown.event.selections, [{ start: 3, end: 5 }, { start: 0, end: 2 }]);
  const send = (op, data = {}) => h.send({ type: 'notebook', id, op, ...data });
  send('focus');
  h.result(shown);
  assert.deepEqual((await h.message()).ranges, initial);
  return { h, id, p, send, inspect };
}

test('show, setter, native range change, selection events, and Save As preserve full notebook selections', async t => {
  const { h, send, inspect, p } = await open(t);
  inspect('set', [[4, 9], [1, 3]]);
  assert.deepEqual((await h.next('notebook')).event.selections, [{ start: 4, end: 5 }, { start: 1, end: 3 }]);
  await h.message();
  inspect('read');
  assert.deepEqual((await h.message()).ranges, [[4, 5], [1, 3]]);
  const selections = [{ start: 2, end: 4 }, { start: 0, end: 1 }];
  send('select', { selections });
  send('select', { selections });
  inspect('read');
  const changed = await h.message();
  assert.deepEqual(changed.ranges, [[2, 4], [0, 1]]);
  assert.deepEqual(changed.history, [changed.ranges]);
  send('saveAs', { path: join(p.root, 'copy.gpnb'), cell: 3, selections });
  const copy = (await h.next('notebook')).event;
  assert.deepEqual(copy.selections, selections);
  h.send({ type: 'notebook', op: 'focus', id: copy.id });
  inspect('read');
  assert.deepEqual((await h.message()).ranges, changed.ranges);
  inspect('set', []);
  assert.deepEqual((await h.next('notebook')).event.selections, [{ start: 0, end: 0 }]);
  await h.stop();
});

test('a batch invokes one compatible controller, skips Markdown, orders cells, deduplicates and cancels', async t => {
  const { h, send, inspect } = await open(t);
  inspect('kernel');
  await h.message();
  send('run', { handles: [4, 0, 3, 1, 1] });
  const pick = await h.next('pick');
  h.result(pick, pick.items.find(i => i.label === 'Inspect Batch').handle);
  assert.deepEqual(await h.message(), { executed: [1, 3, 4], selections: [[3, 5], [0, 2]] });
  const started = new Set();
  while (started.size < 3) {
    const { event } = await h.next('notebook');
    if (event.running) started.add(event.handle);
  }
  send('cancel', { handles: [1, 3, 4] });
  const ended = new Set();
  while (ended.size < 3) {
    const { event } = await h.next('notebook');
    if (!event.running) ended.add(event.handle);
  }
  assert.deepEqual(ended, new Set([1, 3, 4]));
  await h.stop();
});

test('removing noncontiguous cells uses one original-index edit and stale kernel picks cannot execute', async t => {
  const { h, send, inspect } = await open(t);
  inspect('kernel');
  await h.message();
  send('run', { handles: [1, 2, 4] });
  const pick = await h.next('pick');
  send('arrange', { order: [1, 2], cells: [] });
  send('select', { selections: [{ start: 0, end: 1 }] });
  h.result(pick, pick.items.find(i => i.label === 'Inspect Batch').handle);
  inspect('read');
  const after = await h.message();
  assert.deepEqual(after.cells, ['one', 'two']);
  assert.deepEqual(after.ranges, [[0, 1]]);
  send('save');
  assert.equal((await h.next('notebook')).event.revision, 1);
  await h.stop();
});

test('workspace edit updates notebook selections after the native splice acknowledgement', async t => {
  const { h, inspect } = await open(t);
  h.command('test.notebookEdits');
  const request = await h.next('notebookEdits');
  h.result(request, [[{ start: 3, end: 5 }, { start: 2, end: 3 }]]);
  assert.equal((await h.message()).applied, true);
  inspect('read');
  assert.deepEqual((await h.message()).ranges, [[3, 5], [2, 3]]);
  await h.stop();
});
