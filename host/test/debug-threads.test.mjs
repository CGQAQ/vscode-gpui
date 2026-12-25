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

test('the buttons of a thread act on its row, and those of a program only if it has one thread', async t => {
  const { h, action, emit, inspect, until, pause, locals, threads } = await setup(t);
  const row = (does, id, revision = threads().revision) =>
    action('row', { session: threads().session, does, id, revision });
  row('next', 7);
  row('pause');
  row('pause', 7);
  await locals('Worker');
  row('pause', 7);
  const stale = threads();
  // A step takes only its own thread along. The others wait as before.
  row('stepIn', 7);
  await until('state', u => u.status === 'running');
  row('continue', 7, stale.revision);
  pause(7, { allThreadsStopped: true });
  await locals('Worker');
  row('jump', 7);
  row('continue', 0);
  await until('state', u => u.status === 'running');
  emit('thread', { reason: 'exited', threadId: 0 });
  await until('threads', u => u.rows.length === 1);
  row('pause');
  await locals('Worker');
  row('stepOut');
  await until('state', u => u.status === 'running');
  assert.deepEqual((await inspect()).controls, [
    { command: 'pause', threadId: 7 },
    { command: 'stepIn', threadId: 7, singleThread: true },
    { command: 'continue', threadId: 0 },
    { command: 'pause', threadId: 7 },
    { command: 'stepOut', threadId: 7 },
  ]);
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

test('restart the requested frame only, respecting adapter capabilities, context and frame hints', async t => {
  const { h, action, emit, until, pause, inspect, locals } = await setup(t);
  pause(0, { allThreadsStopped: true });
  const first = await until('stack');
  assert.deepEqual(first.frames.map(f => f.canRestart), [true, false]);
  assert.equal((await until('frameSupport')).restart, false);
  action('restartFrame', { context: first.context, id: 0 });
  action('stepIntoTarget', { context: first.context });
  emit('capabilities', { capabilities: { supportsRestartFrame: true } });
  assert.equal((await until('frameSupport')).restart, true);
  action('frame', { id: 1, context: first.context });
  const { context } = await until('stack', u => u.selected === 1);
  await locals('Main');
  action('restartFrame', { context: first.context, id: 0 });
  action('restartFrame', { context, id: 1 });
  action('restartFrame', { context, id: 500 });
  assert.deepEqual((await inspect()).controls, []);
  action('restartFrame', { context, id: 0 });
  await locals('Worker');
  assert.deepEqual((await inspect()).controls, [{ command: 'restartFrame', frameId: 0 }]);
  pause(0, { reason: 'restart' });
  await locals('Main');
  assert.equal((await inspect()).active.frame, 0);
  await h.stop();
});

test('step-in targets use the selected frame, preserve target zero and close after capability loss', async t => {
  const { h, action, emit, until, pause, inspect, locals } = await setup(t, { frameControl: true });
  pause(7, { allThreadsStopped: true });
  const first = await until('stack');
  action('frame', { id: 1, context: first.context });
  const { context } = await until('stack', u => u.selected === 1);
  assert.equal((await until('frameSupport')).targets, true);
  action('stepIntoTarget', { context });
  const cancelled = await h.next('pick');
  emit('capabilities', { capabilities: { supportsStepInTargetsRequest: false } });
  assert.equal((await h.next('dismissPick')).requestId, cancelled.requestId);
  h.result(cancelled, 0);
  action('stepIntoTarget', { context });
  emit('capabilities', { capabilities: { supportsStepInTargetsRequest: true } });
  await until('frameSupport', u => u.targets);
  action('stepIntoTarget', { context });
  const pick = await h.next('pick');
  assert.equal(pick.title, 'Step Into Target');
  assert.deepEqual(pick.items[1], { label: 'read()', handle: 1, description: 'Line 12:10' });
  h.result(pick, 1);
  await locals('Main');
  const { controls, active } = await inspect();
  assert.deepEqual(controls, [
    { command: 'stepInTargets', frameId: 1 }, { command: 'stepInTargets', frameId: 1 },
    { command: 'stepIn', threadId: 7, singleThread: true, targetId: 0 },
  ]);
  assert.equal(active.thread, 0);
  await h.stop();
});

test('delayed step targets and stale picker replies cannot step after switching thread or frame', async t => {
  const { h, action, until, pause, inspect, row } = await setup(t, { frameControl: true, delayTargets: true });
  pause(0, { allThreadsStopped: true });
  const first = await until('stack');
  action('stepIntoTarget', { context: first.context });
  await until('output', u => u.text === 'Targets pending');
  row(7);
  const second = await until('stack');
  h.command('threaded.flush');
  await until('output', u => u.text === 'Requests flushed');
  action('stepIntoTarget', { context: second.context });
  const pending = await h.next('pick');
  action('frame', { context: second.context, id: 1 });
  assert.equal((await h.next('dismissPick')).requestId, pending.requestId);
  h.result(pending, 1);
  await until('stack', u => u.selected === 1);
  assert.deepEqual((await inspect()).controls.map(c => c.command), ['stepInTargets', 'stepInTargets']);
  await h.stop();
});

test('an empty target list never falls back to a plain step', async t => {
  const { h, action, until, pause, inspect } = await setup(t, { frameControl: true, targets: [] });
  pause(0);
  const { context } = await until('stack');
  action('stepIntoTarget', { context });
  assert.match((await h.next('message')).text, /No step targets/);
  assert.deepEqual((await inspect()).controls, [{ command: 'stepInTargets', frameId: 0 }]);
  await h.stop();
});

test('a restart acknowledgement arriving after the next stop cannot clear its new frame', async t => {
  const { h, action, until, pause, inspect, locals } = await setup(t, { frameControl: true, delayResume: true });
  pause(0);
  const { context } = await until('stack');
  action('restartFrame', { context, id: 0 });
  await until('output', u => u.text === 'Resume pending');
  pause(0, { reason: 'restart' });
  assert.notEqual((await until('stack')).context, context);
  await locals('Main');
  h.command('threaded.flush');
  await until('output', u => u.text === 'Requests flushed');
  assert.equal((await inspect()).active.frame, 0);
  await h.stop();
});

test('extension commands navigate paged stacks, step into a target and restart the active frame', async t => {
  const { h, until, pause, inspect, locals } = await setup(t, { paged: true, frameControl: true, frameEvents: true });
  const command = name => h.send({ type: 'command', id: 'threaded.frameCommand', args: [name] });
  pause(7, { allThreadsStopped: true });
  const first = await until('stack');
  assert.equal(first.frames.length, 50);
  assert.equal(first.more, true);
  assert.equal(first.frames[2].canRestart, false);
  await locals('Worker');
  for (const [name, index] of [
    ['callStackBottom', 51], ['callStackDown', 0], ['callStackUp', 51],
    ['callStackTop', 0], ['callStackDown', 1], ['callStackDown', 3],
  ]) {
    command(name);
    const stack = await until('stack');
    assert.equal(stack.selected, index);
    assert.equal(stack.frames.length, 52);
    assert.equal(stack.more, false);
    await locals('Worker');
    assert.equal((await inspect()).active.frame, index);
  }
  command('stepIntoTarget');
  h.result(await h.next('pick'), 1);
  await until('state', u => u.reason === 'step');
  await locals('Worker');
  command('restartFrame');
  await until('state', u => u.reason === 'restart');
  await locals('Worker');
  assert.deepEqual((await inspect()).controls, [
    { command: 'stepInTargets', frameId: 3 },
    { command: 'stepIn', threadId: 7, targetId: 0, singleThread: true },
    { command: 'restartFrame', frameId: 0 },
  ]);
  await h.stop();
});

test('loading more stack frames never mixes replies between threads and restores a deeper selection', async t => {
  const { h, until, pause, action, locals, row } = await setup(t, { paged: true, delayPage: true });
  pause(0, { allThreadsStopped: true });
  const main = await until('stack');
  action('callStackMore', { context: main.context });
  await until('output', u => u.text === 'Stack pending');
  row(7);
  const worker = await until('stack');
  h.command('threaded.flush');
  await until('output', u => u.text === 'Requests flushed');
  action('callStackMore', { context: worker.context });
  const loaded = await until('stack');
  assert.equal(loaded.selected, 50);
  assert.equal(loaded.frames[50].name, 'Worker frame 50');
  row(0);
  await locals('Main');
  row(7);
  assert.equal((await until('stack')).selected, 50);
  await h.stop();
});

test('failed restart, picker cancellation and out-of-range choices keep the frame usable', async t => {
  const { h, action, until, pause, inspect } = await setup(t, { frameControl: true, rejectRestart: true, legacy: true });
  pause(7);
  const { context } = await until('stack');
  action('restartFrame', { id: 0, context });
  assert.equal((await h.next('error')).text, 'Cannot restart native frame');
  action('stepIntoTarget', { context });
  h.result(await h.next('pick'), 0, false);
  action('stepIntoTarget', { context });
  h.result(await h.next('pick'), 100);
  action('watch', { context, expression: 'owner' });
  assert.equal((await until('watch')).item.value, 'Worker');
  action('stepIntoTarget', { context });
  h.result(await h.next('pick'), 0);
  await until('state', u => u.status === 'running');
  assert.deepEqual((await inspect()).controls.filter(c => c.command === 'stepIn'), [
    { command: 'stepIn', threadId: 7, targetId: 21 },
  ]);
  await h.stop('Error: Cannot restart native frame');
});

test('reverse controls require a capable focused stop and a current native snapshot', async t => {
  const { h, action, emit, until, inspect, pause, row, locals, threads } = await setup(t);
  async function shortcutEnabled() {
    const { bindings } = await h.next('menus');
    return bindings.find(b => b.id === 'workbench.action.debug.stepBack').enabled;
  }
  const reverse = (snapshot = threads(), data) => action('stepBack', {
    sessionId: snapshot.session, threadId: snapshot.selected, revision: snapshot.revision, ...data,
  });
  pause(0, { allThreadsStopped: true });
  await locals('Main');
  const old = threads();
  assert.equal(old.stepBack, false);
  assert.equal(await shortcutEnabled(), 0);
  reverse();
  action('reverseContinue');
  row(7, 'reverseContinueThread');
  emit('capabilities', { capabilities: { supportsStepBack: true } });
  await until('threads', u => u.stepBack);
  while (!await shortcutEnabled()) { /* advance through starting, running and paused */ }
  reverse(old);
  reverse(threads(), { sessionId: 'another' });
  reverse(threads(), { threadId: 7 });
  assert.deepEqual((await inspect()).controls, []);
  reverse();
  await locals('Worker');
  assert.equal(threads().rows.find(r => r.id === 0).paused, false);
  emit('capabilities', { capabilities: { supportsStepBack: false } });
  await until('threads', u => !u.stepBack);
  assert.equal(await shortcutEnabled(), 0);
  reverse();
  action('reverseContinue');
  assert.deepEqual((await inspect()).controls, [{ command: 'stepBack', threadId: 0, singleThread: true }]);
  await h.stop();
});

test('reverse commands preserve an early step stop and resume all threads from the selected worker', async t => {
  const { h, until, inspect, pause, row, locals, threads } = await setup(t, { reverse: true, reverseEvents: true });
  const command = name => h.send({ type: 'command', id: 'threaded.frameCommand', args: [name] });
  assert.equal(threads().stepBack, true);
  command('reverseContinue');
  assert.deepEqual((await inspect()).controls, []);
  pause(0, { allThreadsStopped: true });
  await locals('Main');
  row(7);
  const first = await until('stack');
  await locals('Worker');
  command('stepBack');
  await until('state', u => u.reason === 'step');
  assert.notEqual((await until('stack')).context, first.context);
  await locals('Worker');
  assert.equal(threads().rows.every(r => r.paused), true);
  command('reverseContinue');
  await until('state', u => u.status === 'running');
  await until('threads', u => !u.rows.some(r => r.paused));
  assert.deepEqual((await inspect()).controls, [
    { command: 'stepBack', threadId: 7, singleThread: true },
    { command: 'reverseContinue', threadId: 7 },
  ]);
  await h.stop();
});

test('thread-only reverse continue leaves another selected thread and frame intact', async t => {
  const { h, inspect, pause, row, locals, until, threads } = await setup(t, { reverse: true });
  pause(7, { allThreadsStopped: true });
  await locals('Worker');
  row(0, 'reverseContinueThread');
  await until('threads', u => !u.rows.find(r => r.id === 0).paused);
  assert.equal(threads().selected, 7);
  assert.deepEqual((await inspect()).controls, [{ command: 'reverseContinue', threadId: 0, singleThread: true }]);
  assert.equal((await inspect()).active.frame, 0);
  await h.stop();
});

test('reverse debugging works without frames and respects partial replies on legacy adapters', async t => {
  const { h, action, pause, until, inspect, row } = await setup(t, {
    reverse: true, legacy: true, partial: true, emptyStack: true,
  });
  pause(7, { allThreadsStopped: true });
  await until('threads', u => u.selected === 7);
  row(0, 'reverseContinueThread');
  action('reverseContinue');
  await until('threads', u => u.selected === 0);
  action('stepBack');
  await until('state', u => u.status === 'running');
  assert.deepEqual((await inspect()).controls, [
    { command: 'reverseContinue', threadId: 7 }, { command: 'stepBack', threadId: 0 },
  ]);
  await h.stop();
});

test('reverse cancels open target pickers and duplicate requests cannot clear a newer stop', async t => {
  const { h, action, until, inspect, pause, locals } = await setup(t, {
    frameControl: true, reverse: true, delayResume: true,
  });
  pause(7);
  const { context } = await until('stack');
  await locals('Worker');
  action('stepIntoTarget', { context });
  const pick = await h.next('pick');
  action('reverseContinue');
  assert.equal((await h.next('dismissPick')).requestId, pick.requestId);
  h.result(pick, 0);
  await until('output', u => u.text === 'Resume pending');
  action('stepBack');
  pause(7);
  assert.notEqual((await until('stack')).context, context);
  await locals('Worker');
  h.command('threaded.flush');
  await until('output', u => u.text === 'Requests flushed');
  assert.deepEqual((await inspect()).controls, [
    { command: 'stepInTargets', frameId: 0 }, { command: 'reverseContinue', threadId: 7 },
  ]);
  assert.equal((await inspect()).active.thread, 7);
  await h.stop();
});

test('a rejected step back keeps the frame available for a different resume command', async t => {
  const { h, action, pause, until, locals, inspect } = await setup(t, { reverse: true, rejectReverse: true });
  pause(0);
  await locals('Main');
  action('stepBack');
  assert.equal((await h.next('error')).text, 'No execution history');
  assert.equal((await inspect()).active.thread, 0);
  action('continue');
  await until('state', u => u.status === 'running');
  await h.stop('Error: No execution history');
});
