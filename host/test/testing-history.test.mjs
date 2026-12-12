import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { project, launch } from './helpers.mjs';

async function setup(t) {
  const h = await launch(t, project(t), resolve('test/testing-fixture'));
  const send = (op, id) => h.send({ type: 'testing', op, id });
  const find = (s, label) => s.items.find(item => item.label === label);
  async function until(matches) {
    for (;;) {
      const { snapshot } = await h.next('testing');
      if (matches(snapshot)) return snapshot;
    }
  }
  async function observe() {
    h.command('fixture.results');
    return h.message();
  }
  send('open');
  const initial = await until(s => find(s, 'Suite'));
  send('toggle', find(initial, 'Suite').id);
  const tree = await until(s => find(s, 'Passing'));
  return { h, send, until, observe, find, ok: find(tree, 'Passing').id };
}

test('completed test snapshots retain tree, output, task messages and exact rerun targets', async t => {
  const { h, send, until, observe, find, ok } = await setup(t);
  send('run');
  await until(s => s.historySize === 1);
  const api = await observe();
  assert.equal(api.observed, 1);
  assert.deepEqual(api.items.find(i => i.label === 'Failing').states,
    [{ state: 4, duration: 9, messages: ['wrong result'] }]);
  h.command('testing.reRunFailedFromLastRun');
  const rerun = await until(s => s.historySize === 2);
  assert.match(rerun.output, /wrong result/);
  assert.doesNotMatch(rerun.output, /All good/);
  send('run', ok);
  await until(s => s.historySize === 3);
  send('refresh');
  await until(s => find(s, 'Refreshed'));
  h.command('testing.showHistory');
  const pick = await h.next('pick');
  assert.equal(pick.items.length, 3);
  assert.equal(pick.items[2].detail, '1 passed, 1 failed, 0 skipped');
  h.result(pick, 2);
  const past = await until(s => s.historical);
  assert.equal(find(past, 'Suite').state, 'failed');
  assert.equal(find(past, 'Passing').runnable, false);
  assert.match(past.output, /Expected: 1\nActual: 2/);
  send('toggle', find(past, 'Suite').id);
  await until(s => s.historical && s.items.length === 2);
  h.command('fixture.detachedTests');
  const still = await until(s => s.historySize === 4);
  assert.equal(still.historical.id, past.historical.id);
  assert.equal(still.output, past.output);
  h.command('testing.showMostRecentOutput');
  const current = await until(s => !s.historical);
  assert.ok(find(current, 'Refreshed'));
  assert.match(current.output, /outside run/);
  send('rerun', past.historical.id);
  const all = await until(s => s.historySize === 5);
  assert.match(all.output, /All good/);
  assert.match(all.output, /wrong result/);
  h.command('testing.clearTestResults');
  const cleared = await until(s => !s.historySize);
  assert.equal(cleared.output, '');
  assert.ok(cleared.items.every(i => i.state === 'unset'));
  await h.stop();
});

test('multiple tasks keep their own states, transient runs are not published, and coverage resolves lazily', async t => {
  const { h, until, observe, find } = await setup(t);
  h.command('fixture.concurrentTasks');
  const all = await until(s => s.historySize === 1);
  assert.equal(find(all, 'Passing').state, 'failed');
  assert.equal(find(all, 'Passing').duration, 14);
  const api = await observe();
  assert.deepEqual(api.items.find(i => i.label === 'Passing').states,
    [{ state: 4, duration: 14, messages: ['first error'] }, { state: 3, duration: 3, messages: [] }]);
  h.command('fixture.temporaryRun');
  const temporary = await until(s => s.output.includes('Temporary'));
  assert.equal(temporary.historySize, 1);
  assert.equal((await observe()).observed, 1);
  h.command('testing.coverageAll');
  await until(s => s.historySize === 2);
  const coverage = await observe();
  assert.equal(coverage.count, 2);
  assert.deepEqual(coverage.coverage, [9]);
  await h.stop();
});
