import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { project, launch } from './helpers.mjs';

async function setup(t) {
  const p = project(t);
  const h = await launch(t, p, resolve('test/coverage-fixture'));
  h.command('testing.coverageAll');
  const { files, tests } = await h.next('testCoverage');
  const details = (file, request = 1, test) => h.send({ type: 'testing', op: 'coverageDetails', id: file.id, request, test });
  assert.equal(files.length, 3);
  assert.equal(files[0].path, p.path);
  assert.deepEqual(files.map(f => [f.task, f.covered, f.total]), [['Unit', 2, 3], ['Unit', 1, 3], ['Integration', 0, 3]]);
  return { h, files, details, tests };
}

test('file details use the latest matching report, task and zero-based UTF-16 coordinates', async t => {
  const { h, files, details } = await setup(t);
  details(files[0]);
  const { id, request, entries } = await h.next('testCoverageDetails');
  assert.equal(id, files[0].id);
  assert.equal(request, 1);
  assert.deepEqual(entries.map(e => [e.count, e.start.line, e.start.character, e.end.line, e.end.character, e.missedBranches, e.declaration]), [
    [7, 0, 2, 0, 6, 0, false], [0, 1, 0, 1, 0, 0, false],
    [1, 2, 0, 3, 0, 1, false], [2, 3, 0, 3, 0, 0, true],
  ]);
  details(files[1], 2);
  assert.deepEqual(await h.message(), { waiting: true });
  details(files[2], 3);
  assert.deepEqual(await h.message(), { cancelled: true });
  const next = await h.next('testCoverageDetails');
  assert.equal(next.request, 3);
  assert.deepEqual(next.entries.map(e => e.count), [0]);
  await h.stop();
});

for (const op of ['testing.runAll', 'testing.cancelRun', 'testing.clearTestResults',
  'fixture.disposeCoverageController', 'fixture.disposeCoverageProfile']) {
  test(op + ' cancels pending file coverage and drops stale requests', async t => {
    const { h, files, details } = await setup(t);
    details(files[1]);
    assert.deepEqual(await h.message(), { waiting: true });
    h.command(op);
    assert.deepEqual((await h.next('testCoverage')).files, []);
    assert.deepEqual(await h.message(), { cancelled: true });
    details(files[0], 2);
    h.command('fixture.coverageBarrier');
    assert.deepEqual(await h.message(), { barrier: true });
    assert.ok(!h.pendingTypes().includes('testCoverageDetails'));
    await h.stop();
  });
}

test('rerun replaces task handles and selecting a new editor cancels without dropping the report', async t => {
  const { h, files, details } = await setup(t);
  h.command('testing.reRunLastRun');
  assert.deepEqual((await h.next('testCoverage')).files, []);
  const { files: current } = await h.next('testCoverage');
  assert.equal(current.length, 3);
  assert.ok(current.every(file => !files.some(old => file.id === old.id)));
  details(current[1], 1);
  assert.deepEqual(await h.message(), { waiting: true });
  h.send({ type: 'testing', op: 'cancelCoverage' });
  assert.deepEqual(await h.message(), { cancelled: true });
  details(files[0], 2);
  details(current[0], 3);
  const next = await h.next('testCoverageDetails');
  assert.equal(next.request, 3);
  assert.equal(next.entries[0].count, 7);
  h.send({ type: 'testing', op: 'closeCoverage' });
  assert.deepEqual((await h.next('testCoverage')).files, []);
  await h.stop();
});

test('provider errors and missing details are distinct and do not leak extension errors', async t => {
  const { h, files, details } = await setup(t);
  h.command('fixture.failCoverage');
  assert.deepEqual(await h.message(), { mode: 'error' });
  details(files[0], 1);
  const failed = await h.next('testCoverageDetails');
  assert.deepEqual(failed.entries, []);
  assert.equal(failed.error, 'The extension could not load coverage for this file.');
  h.command('fixture.emptyCoverage');
  assert.deepEqual(await h.message(), { mode: 'empty' });
  details(files[0], 2);
  const empty = await h.next('testCoverageDetails');
  assert.deepEqual(empty.entries, []);
  assert.equal(empty.error, undefined);
  await h.stop();
});

test('test filters use the report’s original test items, task and file, excluding replaced or duplicate entries', async t => {
  const { h, files, details, tests } = await setup(t);
  assert.deepEqual(tests.map(t => t.label), ['Exercises both files', 'Delayed response', 'Single file']);
  assert.match(tests[2].description, /Codec/);
  assert.deepEqual(files.map(f => f.tests), [[0, 1, 2], [0], []]);
  assert.ok(!JSON.stringify({ files, tests }).includes('coverage-fixture'));
  for (const [command, inEditor] of [['testing.coverageFilterToTest', false], ['testing.coverageFilterToTestInEditor', true]]) {
    h.command(command);
    assert.equal((await h.next('testCoverageFilter')).inEditor, inEditor);
  }
  h.command('fixture.reparentCoveredTest');
  assert.deepEqual(await h.message(), { reparented: true });
  for (const [file, filter, counts] of [
    [0, 0, [4]], [0, 2, [3, 0]], [1, 0, [6]], [0, undefined, [7, 0, 1, 2]],
  ]) {
    details(files[file], 1, filter);
    const reply = await h.next('testCoverageDetails');
    assert.equal(reply.test, filter);
    assert.deepEqual(reply.entries.map(e => e.count), counts);
  }
  await h.stop();
});

test('a stale report, unrelated task or forged test cannot cancel or replace a current request', async t => {
  const { h, files, details } = await setup(t);
  h.command('testing.reRunLastRun');
  await h.next('testCoverage');
  const { files: current } = await h.next('testCoverage');
  details(current[0], 1, 1);
  assert.deepEqual(await h.message(), { testWaiting: true });
  for (const [file, filter] of [[files[0], 0], [current[2], 0], [current[1], 2],
    [current[0], '0'], [current[0], -1], [current[0], 999], [current[0], 0.5]]) details(file, 2, filter);
  h.command('fixture.coverageBarrier');
  assert.deepEqual(await h.message(), { barrier: true });
  assert.ok(!h.pendingTypes().includes('testCoverageDetails'));
  details(current[0], 3, 2);
  assert.deepEqual(await h.message(), { testCancelled: true });
  const fresh = await h.next('testCoverageDetails');
  assert.equal(fresh.request, 3);
  assert.equal(fresh.entries[0].count, 3);
  details(current[0], 4, 1);
  assert.deepEqual(await h.message(), { testWaiting: true });
  h.command('fixture.disposeCoverageProfile');
  assert.deepEqual((await h.next('testCoverage')).files, []);
  assert.deepEqual(await h.message(), { testCancelled: true });
  h.command('fixture.coverageBarrier');
  assert.deepEqual(await h.message(), { barrier: true });
  assert.ok(!h.pendingTypes().includes('testCoverageDetails'));
  await h.stop();
});

test('empty and failed test callbacks never fall back to aggregate counts', async t => {
  const { h, files, details } = await setup(t);
  for (const [mode, error] of [['empty', undefined], ['fail', 'The extension could not load coverage for this file.']]) {
    h.command('fixture.' + mode + 'Coverage');
    await h.message();
    details(files[0], 1, 0);
    const failed = await h.next('testCoverageDetails');
    assert.deepEqual(failed.entries, []);
    assert.equal(failed.error, error);
  }
  await h.stop();
});
