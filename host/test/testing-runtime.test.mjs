import assert from 'node:assert/strict';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const find = (snapshot, name) => snapshot.items.find(i => i.label === name);
const configure = 'testing.configureProfile';
const defaults = 'testing.selectDefaultTestProfiles';

async function setup(t, p = project(t)) {
  const h = await launch(t, p, 'test/testing-fixture');
  const send = (op, id) => h.send({ type: 'testing', op, id });
  async function until(match) {
    for (;;) {
      const { snapshot } = await h.next('testing');
      if (match(snapshot)) return snapshot;
    }
  }
  send('open');
  const tree = await until(s => find(s, 'Suite'));
  send('toggle', find(tree, 'Suite').id);
  await until(s => find(s, 'Passing'));
  return { h, send, until };
}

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
  assert.match(completed.output, /Excluded: Just Added/);
  assert.match(completed.output, /Failing: API failure/);
  assert.equal(find(completed, 'Passing').duration, 8);
  assert.equal(find(completed, 'Failing').state, 'failed');
  assert.equal(find(completed, 'Just Added').state, 'unset');
  h.command('fixture.retire');
  const partial = await until(s => find(s, 'Failing')?.state === 'unset');
  assert.equal(find(partial, 'Passing').state, 'passed');
  assert.equal(find(partial, 'Suite').state, 'passed');
  h.send({ type: 'command', id: 'fixture.retire', args: [true] });
  const cleared = await until(s => s.items.every(i => i.state === 'unset'));
  assert.equal(cleared.historySize, 1);
  h.command('fixture.results');
  const observed = await h.message();
  assert.deepEqual(observed.items.find(i => i.label === 'Failing').states,
    [{ state: 4, duration: 5, messages: ['API failure'] }]);
  h.command('fixture.retireDuringRun');
  const retired = await until(s => !s.running && s.historySize === 2);
  assert.equal(find(retired, 'Passing').state, 'unset');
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
  assert.match(result.output, /Alternate task/);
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
  assert.match(run.output, /Alternate task/);
  assert.match(run.output, /wrong result/);
  h.result(await pickRunProfiles(h), [0]);
  send('rerun');
  const replay = await until(s => !s.running && s.historySize === 2);
  assert.match(replay.output, /Alternate task/);
  assert.match(replay.output, /wrong result/);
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
