import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

async function tested(t, more) {
  const p = project(t), h = await launch(t, p, resolve('test/debug-session'));
  const update = async match => {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === 'sessions' && match(update.sessions)) return update.sessions;
    }
  };
  h.send({ type: 'command', id: 'session.test', args: [{ type: 'session', request: 'launch', name: 'Tested', program: p.path, ...more }] });
  const run = async () => {
    h.result(await h.next('pick'), 0);
    await update(([session]) => session?.status === 'running');
  };
  await run();
  const seen = async () => {
    h.command('session.seen');
    return (await h.message()).seen.map(([name]) => name).filter(name => !name.endsWith('setBreakpoints'));
  };
  return { h, update, seen, run, stop: () => h.send({ type: 'debug', action: 'stop' }) };
}

test('Stop cancels the run of tests, and its end stops their program', async t => {
  const { h, update, seen, stop } = await tested(t, { patient: true });
  assert.deepEqual(await seen(), ['Tested launch']);
  stop();
  assert.equal(await h.message(), 'cancelled');
  assert.deepEqual(await seen(), []);
  h.command('session.endTest');
  await update(sessions => !sessions.length);
  assert.deepEqual(await seen(), ['Tested disconnect']);
  await h.stop();
});

test('a second Stop goes to the program', async t => {
  const { h, update, seen, stop } = await tested(t, { patient: true });
  stop();
  assert.equal(await h.message(), 'cancelled');
  stop();
  await update(sessions => !sessions.length);
  assert.deepEqual(await seen(), ['Tested launch', 'Tested disconnect']);
  await h.stop();
});

test('Restart runs the tests again', async t => {
  const { h, update, seen, run } = await tested(t);
  h.send({ type: 'debug', action: 'restart' });
  assert.equal(await h.message(), 'cancelled');
  await update(sessions => !sessions.length);
  await run();
  assert.deepEqual(await seen(), ['Tested launch', 'Tested disconnect', 'Tested launch']);
  await h.stop();
});
