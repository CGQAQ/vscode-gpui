import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

async function setup(t, options = {}) {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/launch.json'), JSON.stringify({
    configurations: [{ name: 'Thread demo', type: 'threaded', request: 'launch', ...options }],
  }));
  const h = await launch(t, p, resolve('test/thread-debug'));
  const history = [];
  let threads;
  const action = (action, data) => h.send({ type: 'debug', action, ...data });
  const emit = (event, body) => h.send({ type: 'command', id: 'threaded.event', args: [event, body] });
  const until = async (kind, matches = () => true) => {
    for (;;) {
      const { update } = await h.next('debug');
      history.push(update);
      if (update.kind === 'threads') threads = update;
      if (update.kind === kind && matches(update)) return update;
    }
  };
  const inspect = async () => { h.command('threaded.inspect'); return h.message(); };
  const row = (id, actionName = 'thread', snapshot = threads) =>
    action(actionName, { sessionId: snapshot.session, id, revision: snapshot.revision });
  const pause = (threadId, extra) => emit('stopped', { reason: 'breakpoint', threadId, ...extra });
  const locals = name => until('variables', u => u.parent === 31 && u.items[0].value === name);
  action('start');
  h.result(await h.next('pick'), 0);
  await until('state', u => u.status === 'running');
  if (!options.rejectList) await until('threads', u => u.rows.length === 2);
  return { h, action, emit, until, inspect, pause, row, locals, history, threads: () => threads };
}

test('all-thread stops, selected frame restore, thread-only step, pause and extension focus', async t => {
  const { h, action, inspect, until, pause, row, locals, threads } = await setup(t);
  assert.deepEqual(threads().rows.map(r => [r.id, r.paused]), [[0, false], [7, false]]);
  assert.equal(threads().singleThread, true);
  pause(0, { allThreadsStopped: true });
  const first = await until('stack');
  await locals('Main');
  assert.deepEqual(threads().rows.map(r => r.paused), [true, true]);
  action('frame', { id: 1, context: first.context });
  await until('stack', u => u.selected === 1);
  await locals('Main');
  const stale = threads();
  row(7);
  const worker = await until('stack');
  assert.equal(worker.frames[0].name, 'Worker frame 0');
  await locals('Worker');
  action('watch', { context: worker.context, expression: 'owner' });
  assert.equal((await until('watch')).item.value, 'Worker');
  row(0, 'continueThread', stale);
  action('frame', { id: 1, context: first.context });
  action('stepOut', { threadId: 0 });
  const { focus, active, controls } = await inspect();
  assert.deepEqual(controls, []);
  assert.deepEqual(active, { session: 'Thread demo', kind: 'frame', thread: 7, frame: 0 });
  assert.ok(focus.some(e => e?.kind === 'thread' && e.thread === 0));
  assert.equal(focus.at(-1).thread, 7);
  action('next', { threadId: 7 });
  const restored = await until('stack');
  assert.equal(restored.selected, 1);
  await locals('Main');
  assert.equal(threads().rows.find(r => r.id === 7).paused, false);
  row(7, 'pauseThread');
  await locals('Worker');
  row(7, 'continueThread');
  await locals('Main');
  action('continue');
  await until('state', u => u.status === 'running');
  assert.deepEqual((await inspect()).controls, [
    { command: 'next', threadId: 7, singleThread: true },
    { command: 'pause', threadId: 7 },
    { command: 'continue', threadId: 7, singleThread: true },
    { command: 'continue', threadId: 0 },
  ]);
  assert.equal((await inspect()).active, null);
  await h.stop();
});

test('preserveFocusHint, per-thread continued events and thread exit leave other frames live', async t => {
  const { h, action, emit, pause, locals, threads, until, inspect, history } = await setup(t);
  pause(7);
  const stack = await until('stack');
  await locals('Worker');
  pause(0, { preserveFocusHint: true });
  await until('threads', u => u.rows.every(r => r.paused));
  assert.equal(threads().selected, 7);
  emit('continued', { threadId: 0, allThreadsContinued: false });
  await until('threads', u => !u.rows.find(r => r.id === 0).paused);
  assert.equal(history.filter(u => u.kind === 'stack').length, 1);
  action('watch', { context: stack.context, expression: 'owner' });
  assert.equal((await until('watch')).item.value, 'Worker');
  pause(0);
  await locals('Main');
  emit('thread', { reason: 'exited', threadId: 0 });
  await locals('Worker');
  assert.equal(threads().selected, 7);
  assert.equal(threads().rows.length, 1);
  assert.equal((await inspect()).active.thread, 7);
  emit('continued', { threadId: 7 });
  await until('state', u => u.status === 'running');
  await h.stop();
});

test('older thread lists and delayed stack replies do not revive an exited thread', async t => {
  const { h, emit, until, pause, locals, threads, inspect, history } = await setup(t, { delayStack: true });
  pause(0);
  await locals('Main');
  h.command('threaded.delayList');
  pause(7);
  const seen = new Set();
  while (seen.size < 2) seen.add((await until('output')).text);
  assert.deepEqual(seen, new Set(['Stack pending', 'Directory pending']));
  emit('thread', { reason: 'exited', threadId: 7 });
  await locals('Main');
  emit('thread', { reason: 'started', threadId: 8, name: 'New worker' });
  await until('threads', u => u.rows.some(r => r.id === 8));
  h.command('threaded.flush');
  await until('threads', u => u.rows.some(r => r.name === 'New worker'));
  assert.deepEqual(threads().rows.map(r => r.id), [0, 8]);
  assert.equal((await inspect()).active.thread, 0);
  assert.equal(history.some(u => u.kind === 'stack' && u.frames[0].name.startsWith('Worker')), false);
  await h.stop();
});

test('legacy adapter controls omit singleThread and respect explicit partial continue replies', async t => {
  const { h, action, pause, locals, row, threads, inspect } = await setup(t, { legacy: true, partial: true });
  pause(7, { allThreadsStopped: true });
  await locals('Worker');
  assert.equal(threads().singleThread, false);
  row(0, 'continueThread');
  action('continue');
  await locals('Main');
  assert.deepEqual((await inspect()).controls, [{ command: 'continue', threadId: 7 }]);
  await h.stop();
});

test('thread-only stack focus is reported through vscode.debug when an adapter returns no frames', async t => {
  const { h, inspect, pause, until, action } = await setup(t, { emptyStack: true });
  pause(undefined, { allThreadsStopped: true });
  await until('threads', u => u.selected === 0);
  assert.deepEqual((await inspect()).active, { session: 'Thread demo', thread: 0, kind: 'thread' });
  action('continue');
  await until('state', u => u.status === 'running');
  await h.stop();
});

test('a rejected directory request cannot prevent a known stopped thread from opening', async t => {
  const { h, inspect, pause, locals, threads } = await setup(t, { rejectList: true });
  pause(7);
  await locals('Worker');
  assert.equal(threads().rows[0].name, 'Thread 7');
  assert.equal((await inspect()).active.thread, 7);
  await h.stop();
});

test('a delayed continue can only retire stops that existed when the request was issued', async t => {
  const { h, action, pause, locals, until, threads, inspect } = await setup(t, { delayResume: true });
  pause(0);
  await locals('Main');
  action('continue');
  await until('output', u => u.text === 'Resume pending');
  pause(7, { preserveFocusHint: true });
  await until('threads', u => u.rows.every(r => r.paused));
  h.command('threaded.flush');
  await locals('Worker');
  assert.equal(threads().rows.find(r => r.id === 0).paused, false);
  assert.equal((await inspect()).active.thread, 7);
  await h.stop();
});
