import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { project, launch } from './helpers.mjs';

test('Testing discovers lazily, runs selected and all tests, receives updates and cancels', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test/testing-fixture'));
  const send = (op, id) => h.send({ type: 'testing', op, id });
  async function until(predicate) {
    for (;;) {
      const { snapshot } = await h.next('testing');
      if (predicate(snapshot)) return snapshot;
    }
  }
  const find = (s, label) => s.items.find(item => item.label === label);
  send('open');
  const tree = await until(s => find(s, 'Suite'));
  assert.equal(tree.items.length, 2);
  assert.equal(tree.items[0].label, 'Fixture tests');
  assert.equal(tree.items[1].expandable, true);
  const suite = tree.items[1].id;
  send('toggle', suite);
  const children = await until(s => find(s, 'Passing'));
  const ok = find(children, 'Passing');
  assert.equal(ok.runnable, true);
  assert.deepEqual([ok.path, ok.line, ok.column, ok.depth], [p.path, 2, 3, 2]);
  send('run', ok.id);
  const selected = await until(s => !s.running && find(s, 'Passing')?.state === 'passed');
  assert.equal(find(selected, 'Passing').duration, 7);
  assert.equal(find(selected, 'Failing').state, 'unset');
  assert.match(selected.output, /All good/);
  send('run');
  const all = await until(s => !s.running && find(s, 'Failing')?.state === 'failed');
  assert.equal(find(all, 'Suite').state, 'failed');
  assert.match(all.output, /wrong result\nExpected: 1\nActual: 2/);
  send('run', find(children, 'Cancellable').id);
  await until(s => s.running && find(s, 'Cancellable')?.state === 'running');
  send('cancel');
  const cancelled = await until(s => !s.running);
  assert.match(cancelled.output, /Cancelled/);
  assert.equal(find(cancelled, 'Cancellable').state, 'skipped');
  h.command('fixture.detachedTests');
  const detached = await until(s => !s.running && s.output.includes('outside run'));
  assert.equal(find(detached, 'Passing').state, 'errored');
  send('refresh');
  const refreshed = await until(s => find(s, 'Refreshed'));
  assert.equal(find(refreshed, 'Cancellable'), undefined);
  send('toggle', suite);
  await until(s => s.items.length === 2);
  await h.stop();
});

test('cold-start commands wait for discovery and use matching profiles', async t => {
  const h = await launch(t, project(t), resolve('test/testing-fixture'));
  h.send({ type: 'testing', op: 'open' });
  h.command('testing.debugAll');
  async function result() {
    for (;;) {
      const { snapshot } = await h.next('testing');
      if (!snapshot.running && snapshot.output) return snapshot;
    }
  }
  const debug = await result();
  assert.match(debug.output, /Debug task/);
  assert.equal(debug.items[1].state, 'passed');
  h.command('testing.coverageAll');
  assert.match((await result()).output, /test.js .*3\/5 statements/);
  await h.stop();
});
