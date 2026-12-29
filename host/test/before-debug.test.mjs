import assert from 'node:assert/strict';
import { test } from 'node:test';
import { setTimeout as wait } from 'node:timers/promises';
import { failureText, slowTask, startsAnyway, startsUntold } from '../src/tasks/before-debug.mjs';

test('the question after a failed task names what went wrong', () => {
  assert.equal(failureText('Build', { code: 2, errors: 2 }), "Errors exist after running preLaunchTask 'Build'.");
  assert.equal(failureText('Build', { code: undefined, errors: 1 }), "Error exists after running preLaunchTask 'Build'.");
  assert.equal(failureText('Build', { code: 2 }), "The preLaunchTask 'Build' terminated with exit code 2.");
  assert.equal(failureText('Build', { code: null }), "The preLaunchTask 'Build' terminated.");
});

test('only the prompt mode asks', async () => {
  const calls = [];
  const how = mode => ({ mode, ask: async () => calls.push('ask') && undefined, showProblems: () => calls.push('show') });
  assert.equal(await startsAnyway('Build', {}, how('debugAnyway')), true);
  assert.equal(await startsAnyway('Build', {}, how('abort')), false);
  assert.deepEqual(calls, []);
  assert.equal(await startsAnyway('Build', {}, how('showErrors')), false);
  assert.equal(await startsAnyway('Build', {}, how('prompt')), false);
  assert.deepEqual(calls, ['show', 'ask']);
});

test('the answer for all later starts is kept', async () => {
  const told = [], known = new Set();
  const ask = value => async (level, text, detail, buttons) => {
    told.push([level, text, ...buttons.map(({ title }) => title)]);
    return value;
  };
  assert.equal(await startsAnyway('Build', { code: 1 }, { ask: ask(3), remember: () => told.push('kept') }), true);
  assert.deepEqual(told.splice(0), [['warn', "The preLaunchTask 'Build' terminated with exit code 1.",
    '&&Debug Anyway', '&&Show Errors', 'Always Debug Anyway', 'Abort'], 'kept']);
  const configure = () => told.push('configure');
  for (const [value, starts] of [[undefined, false], [2, false], [1, false], [0, true], [3, true]]) {
    assert.equal(await startsUntold('No such task', { known, configure, ask: ask(value) }), starts);
  }
  assert.equal(told.filter(call => call === 'configure').length, 1);
  assert.deepEqual(told[0], ['error', 'No such task', '&&Debug Anyway', 'Configure Task', 'Always Debug Anyway', 'Cancel']);
  assert.equal(await startsUntold('No such task', { known, ask() { assert.fail(); } }), true);
});

const source = { token: undefined, dispose() {} };

test('a slow task shows a notice whose button offers the choices once', async () => {
  const shown = [], picks = [];
  const progress = { $startProgress: (id, { title }) => shown.push([id, title]), $progressEnd: id => shown.push([id]) };
  const quick = slowTask('Quick', { progress, source, id: 1, delay: 60_000 });
  quick.dispose();
  const slow = slowTask('Slow', { progress, source, id: 2, delay: 1, request: event => new Promise(done => picks.push([event, done])) });
  await wait(20);
  const first = slow.choose();
  slow.choose();
  assert.deepEqual(picks.map(([event]) => event.items.map(item => item.label)), [['Debug Anyway', 'Configure Task', 'Abort']]);
  picks[0][1]({ ok: false });
  await first;
  const second = slow.choose();
  picks[1][1]({ ok: true, value: 1 });
  await second;
  assert.deepEqual(await slow.answer, { starts: false, configures: true });
  slow.dispose();
  assert.deepEqual(shown, [[2, "Waiting for preLaunchTask 'Slow'..."], [2]]);
});
