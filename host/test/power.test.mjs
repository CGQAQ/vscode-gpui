import assert from 'node:assert/strict';
import test from 'node:test';
import { createPower } from '../src/power.mjs';
import { launch, project } from './helpers.mjs';

const app = 'prevent-app-suspension', display = 'prevent-display-sleep';

async function session(t, enabled = true) {
  const p = project(t);
  p.env = { CODE_GPUI_NATIVE_POWER: enabled ? '1' : '0' };
  const h = await launch(t, p, 'test/power-fixture');
  if (enabled) assert.deepEqual(await h.next('power'), { type: 'power', op: 'watch' });
  const command = (id, ...args) => h.send({ type: 'command', id: 'demo.' + id, args });
  return { h, command };
}

test('environmentPower reads local state, dispatches eight event kinds and disposes each blocker once', async t => {
  const { h, command } = await session(t);
  command('state');
  const replies = { idleState: 'locked', idleTime: 24, battery: true, thermal: 'fair' };
  for (let i = 0; i < 4; i++) {
    const request = await h.next('power');
    if (request.op === 'idleState') assert.equal(request.threshold, 10);
    assert.ok(Object.hasOwn(replies, request.op));
    h.result(request, replies[request.op]);
    delete replies[request.op];
  }
  assert.deepEqual(await h.message(), ['locked', 24, true, 'fair']);
  for (const [event, value] of [
    ['suspend'], ['resume'], ['lock'], ['unlock'], ['battery', false], ['thermal', 'serious'],
    ['speed', 73], ['speed', 101], ['thermal', 'hot'], ['battery', 'yes'], ['shutdown'],
  ]) h.send({ type: 'power', event, value });
  command('events');
  assert.deepEqual(await h.message(), [
    ['onDidSuspend', null], ['onDidResume', null], ['onDidLockScreen', null], ['onDidUnlockScreen', null],
    ['onDidChangeOnBatteryPower', false], ['onDidChangeThermalState', 'serious'],
    ['onDidChangeSpeedLimit', 73], ['onWillShutdown', null],
  ]);
  for (const [index, mode] of [app, display].entries()) {
    command('start', mode);
    const start = await h.next('power');
    assert.deepEqual([start.op, start.id, start.mode], ['start', index + 1, mode]);
    h.result(start, true);
    assert.deepEqual(await h.message(), [start.id, true]);
  }
  for (const id of [2, 1]) {
    command('stop', id);
    const stop = await h.next('power');
    assert.deepEqual([stop.op, stop.id], ['stop', id]);
    h.result(stop, true);
    assert.equal(await h.message(), false);
  }
  command('start', app);
  const denied = await h.next('power');
  h.result(denied, false);
  assert.deepEqual(await h.next('power'), { type: 'power', op: 'stop', id: denied.id });
  assert.deepEqual(await h.message(), [-1, false]);
  await h.stop();
});

test('the browser-compatible defaults do not claim an idle blocker or start a monitor', async t => {
  const { h, command } = await session(t, false);
  command('state');
  assert.deepEqual(await h.message(), ['unknown', 0, false, 'unknown']);
  command('start', display);
  assert.deepEqual(await h.message(), [-1, false]);
  assert.ok(!h.pendingTypes().includes('power'));
  await h.stop();
});

test('power handlers guard inputs, query native ownership, clean up timeouts and suppress late replies', async () => {
  const frames = [], pending = [];
  const power = createPower({ enabled: true, ext: {}, send: frame => frames.push(frame),
    request(frame) {
      const promise = Promise.withResolvers();
      pending.push({ ...promise, frame });
      return promise.promise;
    },
  });
  const api = power.service;
  await assert.rejects(api.$startPowerSaveBlocker('anything'), TypeError);
  for (const value of [-1, 0, NaN, 1.5, Infinity, '2']) await assert.rejects(api.$getSystemIdleState(value), RangeError);
  assert.equal(await api.$isPowerSaveBlockerStarted(10), false);
  assert.equal(await api.$stopPowerSaveBlocker(10), false);
  assert.equal(pending.length, 0);
  const first = api.$startPowerSaveBlocker(app);
  pending.shift().resolve({ ok: true, value: true });
  assert.equal(await first, 1);
  const state = api.$isPowerSaveBlockerStarted(1);
  assert.deepEqual(pending[0].frame, { type: 'power', op: 'isStarted', id: 1 });
  pending.shift().resolve({ ok: true, value: true });
  assert.equal(await state, true);
  const timedOut = api.$startPowerSaveBlocker(app);
  pending.shift().resolve({ ok: false });
  assert.equal(await timedOut, -1);
  const late = api.$startPowerSaveBlocker(display);
  power.shutdown();
  power.shutdown();
  pending.shift().resolve({ ok: true, value: true });
  assert.equal(await late, -1);
  assert.equal(await api.$isPowerSaveBlockerStarted(1), false);
  assert.deepEqual(frames, [2, 1, 3].map(id => ({ type: 'power', op: 'stop', id })));
  assert.equal(await api.$startPowerSaveBlocker(display), -1);
});

test('an outstanding native start does not block extension host shutdown', async t => {
  const { h, command } = await session(t);
  command('start', display);
  assert.equal((await h.next('power')).op, 'start');
  await h.stop();
});
