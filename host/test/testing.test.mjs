import assert from 'node:assert/strict';
import { dirname, resolve } from 'node:path';
import { test } from 'node:test';
import { project, launch, testStates } from './helpers.mjs';
import { outermost, testsAt } from '../src/tests-here.mjs';

test('Testing discovers lazily, runs selected and all tests, receives updates and cancels', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test/testing-fixture'));
  const send = (op, id) => h.send({ type: 'testing', op, id });
  const until = testStates(h);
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
  assert.match(selected.log, /All good/);
  send('run');
  const all = await until(s => !s.running && find(s, 'Failing')?.state === 'failed');
  assert.equal(find(all, 'Suite').state, 'failed');
  assert.match(all.log, /wrong result\nExpected: 1\nActual: 2/);
  send('run', find(children, 'Cancellable').id);
  await until(s => s.running && find(s, 'Cancellable')?.state === 'running');
  send('cancel');
  const cancelled = await until(s => !s.running);
  assert.match(cancelled.log, /Cancelled/);
  assert.equal(find(cancelled, 'Cancellable').state, 'skipped');
  h.command('fixture.detachedTests');
  const detached = await until(s => !s.running && s.log.includes('outside run'));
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
  const until = testStates(h);
  const debug = await until(s => !s.running && s.historySize === 1);
  assert.match(debug.log, /Debug task/);
  assert.equal(debug.items[1].state, 'passed');
  h.command('testing.coverageAll');
  const covered = await until(s => !s.running && s.historySize === 2);
  assert.deepEqual(covered.run.tasks.map(task => task.coverage), [true]);
  await h.stop();
});

test('the tests of a file and those at the cursor run without an open tree', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test/testing-fixture'));
  const until = testStates(h);
  const run = (op, place) => h.send({ type: 'testing', op, id: null, args: [{ file: p.path, ...place }] });
  // The test begins in the line above.
  run('run', { line: 4, column: 1 });
  const at = await until(s => !s.running && s.historySize === 1);
  assert.equal(at.items[1].state, 'passed');
  assert.match(at.log, /All good/);
  assert.doesNotMatch(at.log, /wrong result/);
  run('run', { line: 1, column: 1 });
  assert.equal((await h.next('message')).text, 'No tests found here');
  run('debug');
  const all = await until(s => !s.running && s.historySize === 2);
  assert.match(all.log, /Debug task/);
  h.send({ type: 'testing', op: 'run', args: [{ file: p.path + 'x' }] });
  assert.equal((await h.next('message')).text, 'No tests found in this file');
  // A folder has the tests of its files.
  h.send({ type: 'testing', op: 'run', args: [{ file: dirname(p.path), under: true }] });
  const below = await until(s => !s.running && s.historySize === 3);
  assert.match(below.log, /All good/);
  h.send({ type: 'testing', op: 'run', args: [{ file: p.path + 'x', under: true }] });
  assert.equal((await h.next('message')).text, 'No tests found in the selected file or folder');
  await h.stop();
});

test('the smallest test around the cursor wins over those above', () => {
  const test = (extId, startLineNumber, endLineNumber) =>
    ({ extId: extId.split('/').join('\0'), range: { startLineNumber, startColumn: 1, endLineNumber, endColumn: 9 } });
  const tests = [test('a/one', 1, 20), test('a/one/two', 3, 6), test('a/one/two/copy', 3, 6), test('b/same', 3, 6),
    test('a/one/four', 8, 9), { extId: 'c' }];
  const names = (line, column = 1) => testsAt(tests, line, column).map(({ extId }) => extId.split('\0').at(-1));
  assert.deepEqual(names(4), ['two', 'same']);
  assert.deepEqual(names(7), ['one']);
  assert.deepEqual(names(30), ['four']);
  assert.deepEqual(testsAt(tests.slice(1), 1, 1), []);
  assert.deepEqual(outermost(tests).map(({ extId }) => extId), ['a\0one', 'b\0same', 'c']);
});
