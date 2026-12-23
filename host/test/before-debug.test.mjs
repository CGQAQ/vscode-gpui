import assert from 'node:assert/strict';
import { test } from 'node:test';
import { setTimeout as wait } from 'node:timers/promises';
import { failureText, slowTask, startsAnyway } from '../src/tasks/before-debug.mjs';

test('the question after a failed task names what went wrong', () => {
  assert.equal(failureText('Build', { code: 2, hasErrors: true }), "Errors exist after running preLaunchTask 'Build'.");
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
