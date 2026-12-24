import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { project, launch } from './helpers.mjs';

async function setup(t, mode = '') {
  const p = project(t);
  const h = await launch(t, { ...p, env: { CODE_GPUI_TEST_DAP_CASE: mode } }, resolve('test/debug-terminal-fixture'));
  const action = action => h.send({ type: 'debug', action, file: p.path });
  action('start');
  const picker = await h.next('pick');
  assert.equal(picker.items[0].label, 'Reviewed terminal');
  h.result(picker, 0);
  return { h, p, stop: () => action('stopAll') };
}

test('review the integrated process once, correlate PID and close at debug stop', async t => {
  const { h, p, stop } = await setup(t);
  const review = await h.next('debugTerminalReview');
  assert.equal(review.config.cwd, p.root);
  assert.deepEqual(review.config.args.slice(2), ['two words', '', '"$HOME";echo $(abc)', 'a\\b']);
  assert.deepEqual(review.config.env, { GPUI_DAP_LITERAL: '"value;$HOME"', TERM_PROGRAM: null });
  assert.equal(review.config.adapter, 'terminalFixture');
  assert.equal(review.config.external, false);
  h.result(review, true);
  const start = await h.next('startDebugTerminal');
  assert.deepEqual(start, { type: 'startDebugTerminal', requestId: start.requestId, reviewId: review.requestId });
  h.result(start, 1234);
  assert.deepEqual(await h.message(), {
    capability: true, correlated: true, succeeded: true, body: { processId: 1234 },
  });
  stop();
  assert.equal((await h.next('closeDebugTerminal')).reviewId, review.requestId);
  await h.stop();
});

test('an external terminal needs the same review and has no process ID', async t => {
  const { h, stop } = await setup(t, 'external');
  const review = await h.next('debugTerminalReview');
  assert.equal(review.config.external, true);
  assert.deepEqual(review.config.args.slice(2), ['two words', '', '"$HOME";echo $(abc)', 'a\\b']);
  h.result(review, true);
  const start = await h.next('startDebugTerminal');
  assert.equal(start.reviewId, review.requestId);
  h.result(start, null);
  assert.deepEqual(await h.message(), { capability: true, correlated: true, succeeded: true, body: {} });
  stop();
  while ((await h.next('debug')).update.status !== 'idle') { /* drain */ }
  await h.stop();
});

test('an external terminal that does not start fails the request', async t => {
  const { h, stop } = await setup(t, 'external');
  h.result(await h.next('debugTerminalReview'), true);
  h.result(await h.next('startDebugTerminal'), null, false);
  const result = await h.message();
  assert.ok(result.correlated && !result.succeeded && !result.body);
  stop();
  await h.stop();
});

test('declining a terminal returns an unsuccessful DAP response without launching', async t => {
  const { h, stop } = await setup(t);
  h.result(await h.next('debugTerminalReview'), false, false);
  const result = await h.message();
  assert.ok(result.capability && result.correlated && !result.succeeded);
  assert.match(result.error, /not approved/);
  assert.ok(!h.pendingTypes().includes('startDebugTerminal'));
  stop();
  await h.stop();
});

for (const stage of ['review', 'start']) {
  test('stop during terminal ' + stage + ' revokes the reservation and ignores late replies', async t => {
    const { h, stop } = await setup(t);
    const review = await h.next('debugTerminalReview');
    let pending = review;
    if (stage === 'start') {
      h.result(review, true);
      pending = await h.next('startDebugTerminal');
    }
    stop();
    assert.equal((await h.next('closeDebugTerminal')).reviewId, review.requestId);
    h.result(pending, stage === 'review' ? true : 1234);
    while ((await h.next('debug')).update.status !== 'idle') { /* drain */ }
    assert.ok(!h.pendingTypes().includes('startDebugTerminal'));
    await h.stop();
  });
}

test('native failures never return stale process IDs', async t => {
  const { h, stop } = await setup(t);
  const review = await h.next('debugTerminalReview');
  h.result(review, true);
  h.result(await h.next('startDebugTerminal'), 0);
  assert.equal((await h.next('closeDebugTerminal')).reviewId, review.requestId);
  const result = await h.message();
  assert.ok(result.correlated && !result.succeeded && !result.body);
  stop();
  await h.stop();
});

for (const mode of ['kind', 'shell', 'invalid', 'nul']) {
  test('reject unsupported DAP runInTerminal input before review: ' + mode, async t => {
    const { h, stop } = await setup(t, mode);
    const result = await h.message();
    assert.ok(result.capability && result.correlated && !result.succeeded && !result.body);
    assert.ok(!h.pendingTypes().includes('debugTerminalReview'));
    stop();
    await h.stop();
  });
}
