import assert from 'node:assert/strict';
import test from 'node:test';
import { launch, project, testStates } from './helpers.mjs';

const find = (snapshot, name) => snapshot.items.find(i => i.label === name);
const configure = 'testing.configureProfile';
const defaults = 'testing.selectDefaultTestProfiles';

async function setup(t, p = project(t)) {
  const h = await launch(t, p, 'test/testing-fixture');
  const send = (op, id) => h.send({ type: 'testing', op, id });
  const until = testStates(h);
  send('open');
  const tree = await until(s => find(s, 'Suite'));
  send('toggle', find(tree, 'Suite').id);
  await until(s => find(s, 'Passing'));
  return { h, send, until };
}

test('results stay for the next time, and are out of date then', async t => {
  const p = project(t);
  const first = await setup(t, p);
  first.send('run');
  const done = await first.until(s => !s.running && s.historySize === 1);
  assert.deepEqual([find(done, 'Failing').state, find(done, 'Failing').outdated], ['failed', false]);
  await first.h.stop();

  const { h, until, send } = await setup(t, p);
  h.command('fixture.results');
  assert.deepEqual((await h.message()).items.find(i => i.label === 'Failing').states.map(({ state }) => state), [4]);
  send('live');
  const old = await until(s => s.historySize === 1);
  assert.deepEqual(['Suite', 'Passing', 'Failing'].map(name => [find(old, name).state, find(old, name).outdated]),
    [['failed', true], ['passed', true], ['failed', true]]);
  assert.deepEqual(old.counts, done.counts);
  assert.equal(old.run.quiet, true);
  assert.deepEqual(old.run.tests.map(test => [test.label, test.states]).sort(),
    done.run.tests.map(test => [test.label, test.states]).sort());
  send('rerun');
  const again = await until(s => !s.running && s.historySize === 2);
  assert.deepEqual([find(again, 'Failing').state, find(again, 'Failing').outdated], ['failed', false]);
  h.command('testing.clearTestResults');
  await until(s => !s.historySize && s.items.every(i => i.state === 'unset'));
  await h.stop();

  const empty = await setup(t, p);
  empty.send('live');
  await empty.until(s => !s.historySize && s.items.every(i => i.state === 'unset'));
  await empty.h.stop();
});

test('one test runs while others do', async t => {
  const { send, until, h } = await setup(t);
  const id = name => ['fixture-tests', 'suite', name].join('\0');
  send('run', id('wait'));
  await until(s => s.running && find(s, 'Cancellable').state === 'running');
  send('run', id('ok'));
  const both = await until(s => find(s, 'Passing').state === 'passed');
  assert.deepEqual([both.running, find(both, 'Cancellable').state], [true, 'running']);
  // Without a test the command is about all of them, and waits its turn.
  send('run');
  send('cancel');
  const done = await until(s => !s.running && s.historySize === 2);
  assert.equal(find(done, 'Failing').state, 'unset');
  await h.stop();
});

test('observer sees existing items, edits, removals, fresh state after resubscription and controller disposal', async t => {
  const { h, send, until } = await setup(t);
  h.command('fixture.observeTests');
  const initial = await h.message();
  assert.deepEqual(initial.roots, ['Fixture tests']);
  assert.deepEqual(initial.added.sort(), ['Cancellable', 'Failing', 'Fixture tests', 'Passing', 'Suite']);
  send('refresh');
  const changed = await h.message();
  assert.ok(changed.updated.includes('Refreshed'));
  assert.deepEqual(changed.removed, ['Cancellable']);
  h.command('fixture.unobserveTests');
  assert.equal(await h.message(), 'released');
  h.command('fixture.observeTests');
  const current = await h.message();
  assert.deepEqual(current.added.sort(), ['Failing', 'Fixture tests', 'Passing', 'Refreshed']);
  h.command('fixture.dropController');
  const removed = await h.message();
  assert.deepEqual(removed.roots, []);
  assert.ok(removed.removed.includes('Fixture tests'));
  assert.equal((await until(s => !s.items.length)).canWatch, false);
  h.command('fixture.unobserveTests');
  assert.equal(await h.message(), 'released');
  await h.stop();
});

test('extension-run tests flush discovery before resolving exclusions and retire results without losing history', async t => {
  const { h, until } = await setup(t);
  h.command('fixture.apiRun');
  const completed = await until(s => !s.running && s.historySize === 1);
  assert.match(completed.log, /Excluded: Just Added/);
  assert.match(completed.log, /Failing: API failure/);
  assert.equal(find(completed, 'Passing').duration, 8);
  assert.equal(find(completed, 'Failing').state, 'failed');
  assert.equal(find(completed, 'Just Added').state, 'unset');
  h.command('fixture.retire');
  const partial = await until(s => find(s, 'Failing')?.outdated);
  assert.deepEqual(['Failing', 'Passing', 'Suite'].map(name => [find(partial, name).state, find(partial, name).outdated]),
    [['failed', true], ['passed', false], ['failed', false]]);
  h.send({ type: 'command', id: 'fixture.retire', args: [true] });
  const old = await until(s => find(s, 'Suite').outdated && find(s, 'Passing').outdated);
  assert.equal(old.historySize, 1);
  assert.equal(find(old, 'Passing').state, 'passed');
  h.command('fixture.results');
  const observed = await h.message();
  assert.deepEqual(observed.items.find(i => i.label === 'Failing').states,
    [{ state: 4, duration: 5, messages: ['API failure'] }]);
  h.command('fixture.retireDuringRun');
  const retired = await until(s => !s.running && s.historySize === 2);
  assert.deepEqual([find(retired, 'Passing').state, find(retired, 'Passing').outdated], ['passed', true]);
  await h.stop();
});

async function pickRunProfiles(h) {
  h.command(defaults);
  const groups = await h.next('pick');
  h.result(groups, groups.items.find(i => i.label === 'Run').handle);
  return h.next('pick');
}

test('choosing a default test profile changes runs and the extension API and persists per workspace', async t => {
  const p = project(t);
  const { h, until, send } = await setup(t, p);
  assert.ok(h.ready.builtinCommands.some(c => c.id === configure));
  assert.ok(h.ready.builtinCommands.some(c => c.id === defaults));
  h.command(configure);
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(i => i.label), ['Run']);
  h.result(pick, 0);
  assert.equal(await h.message(), 'configured');

  const choices = await pickRunProfiles(h);
  assert.equal(choices.canPickMany, true);
  assert.deepEqual(choices.items.map(i => [i.label, i.picked]), [['Run', true], ['Alternate', false]]);
  h.result(choices, [1]);
  send('run');
  const result = await until(s => !s.running && s.historySize === 1);
  assert.match(result.log, /Alternate task/);
  assert.equal(find(result, 'Passing').duration, 3);
  h.command('fixture.defaultState');
  const state = await h.message();
  assert.equal(state.alternate, true);
  assert.equal(state.run, false);
  assert.deepEqual(state.defaults.sort(), [['Alternate', true], ['Run', false]]);
  await h.stop();

  const reopened = await setup(t, p);
  const saved = await pickRunProfiles(reopened.h);
  assert.deepEqual(saved.items.map(i => [i.label, i.picked]), [['Alternate', true], ['Run', false]]);
  reopened.h.result(saved, undefined, false);
  reopened.h.command('fixture.defaultState');
  assert.equal((await reopened.h.message()).alternate, true);
  await reopened.h.stop();
});

test('selecting two default profiles executes both and reruns the original pair', async t => {
  const { h, until, send } = await setup(t);
  h.result(await pickRunProfiles(h), [0, 1]);
  send('run');
  const run = await until(s => !s.running && s.historySize === 1);
  assert.match(run.log, /Alternate task/);
  assert.match(run.log, /wrong result/);
  h.result(await pickRunProfiles(h), [0]);
  send('rerun');
  const replay = await until(s => !s.running && s.historySize === 2);
  assert.match(replay.log, /Alternate task/);
  assert.match(replay.log, /wrong result/);
  await h.stop();
});

test('disposing a test profile invalidates open configuration choices and stops the continuous subscription', async t => {
  const { h, until, send } = await setup(t);
  for (;;) {
    const { palette } = await h.next('menus');
    if (palette[configure] && palette[defaults]) break;
  }
  send('watch', 'fixture-tests');
  await until(s => s.watching);
  h.command(configure);
  const stale = await h.next('pick');
  h.command('fixture.dropRun');
  await until(s => !s.watching && !s.canWatch);
  for (;;) {
    const { palette } = await h.next('menus');
    if (!palette[configure] && !palette[defaults]) break;
  }
  assert.equal((await h.next('message')).text, 'Stopped watching Suite');
  h.result(stale, 0);
  h.command('fixture.defaultState');
  assert.equal((await h.message()).alternate, true);
  await h.stop();
});
