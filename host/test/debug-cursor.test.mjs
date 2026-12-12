import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

async function setup(t, config = {}, launchAtCursor = false) {
  const p = project(t);
  const { path } = p;
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/launch.json'), JSON.stringify({
    configurations: [{ name: 'Cursor demo', type: 'threaded', request: 'launch', cursor: path, ...config }],
  }));
  const h = await launch(t, p, resolve('test/thread-debug'));
  const history = [];
  const action = (action, data) => h.send({ type: 'debug', action, ...data });
  const emit = (event, body) => h.send({ type: 'command', id: 'threaded.event', args: [event, body] });
  const until = async (kind, matches = () => true) => {
    for (;;) {
      const { update } = await h.next('debug');
      history.push(update);
      if (update.kind === kind && matches(update)) return update;
    }
  };
  const inspect = async () => { h.command('threaded.inspect'); return (await h.message()).controls; };
  const points = async () => { h.command('threaded.points'); return h.message(); };
  const pause = async (threadId = 0) => {
    emit('stopped', { reason: 'breakpoint', threadId });
    return until('stack');
  };
  const running = () => until('state', u => u.status === 'running');
  if (launchAtCursor) action('runToCursor', { path, line: 5, column: 3 });
  else action('start');
  h.result(await h.next('pick'), 0);
  await running();
  return { h, path, action, emit, until, inspect, points, pause, running, history };
}

test('Run to Cursor preserves persistent conditions, merges live edits and clears on any stop', async t => {
  const { h, path, action, pause, running, until, inspect, points, history } = await setup(t);
  action('edit', { path, line: 3, field: 'condition', value: 'x > 2' });
  await until('points', update => update.points[0]?.verified);
  const { context } = await pause(7);
  action('runToCursor', { path, line: 5, column: 11, context });
  await running();
  assert.deepEqual(await points(), [[2, 'x > 2']]);
  action('toggle', { path, line: 4 });
  await until('points', update => update.points[1]?.verified);
  await pause(0);
  const calls = await inspect();
  const conditional = { line: 3, condition: 'x > 2' };
  assert.deepEqual(calls.filter(c => c.command === 'setBreakpoints').map(c => c.breakpoints), [
    [conditional], [conditional, { line: 5 }], [conditional, { line: 4 }, { line: 5 }], [conditional, { line: 4 }],
  ]);
  assert.deepEqual(calls.filter(c => c.command === 'continue'), [{ command: 'continue', threadId: 7 }]);
  assert.ok(history.filter(u => u.kind === 'points').every(u => !u.points.some(point => point.line === 5)));
  assert.deepEqual(await points(), [[2, 'x > 2'], [3, null]]);
  await h.stop();
});

test('Run to Cursor keeps a same-line UTF-16 column and a newer stop preceding the continue response', async t => {
  const { h, path, pause, until, inspect } = await setup(t, { cursorEvents: true });
  await pause();
  h.send({ type: 'document', path, text: '🌕x', languageId: 'javascript', version: 1, active: true, dirty: false,
    activePosition: { line: 0, character: 2 } });
  h.send({ type: 'command', id: 'threaded.cursorCommand', args: ['editor.debug.action.runToCursor'] });
  await until('state', u => u.reason === 'cursor');
  await until('stack');
  const calls = await inspect();
  assert.deepEqual(calls.map(c => c.command), ['setBreakpoints', 'continue', 'setBreakpoints']);
  assert.deepEqual(calls[0].breakpoints, [{ line: 1, column: 3 }]);
  assert.deepEqual(calls[2].breakpoints, []);
  await h.stop();
});

test('Run to Cursor configures the chosen launch and leaves extension breakpoints untouched', async t => {
  const { h, pause, inspect, points } = await setup(t, {}, true);
  assert.deepEqual(await points(), []);
  await pause();
  assert.deepEqual((await inspect()).map(c => c.breakpoints), [[{ line: 5 }], []]);
  await h.stop();
});

for (const [label, config, message] of [
  ['failed binding', { unverifiedLine: 2 }, 'No instructions here'],
  ['failed continue', { rejectContinue: true }, 'Continue rejected'],
]) test('Run to Cursor restores the original settings after a ' + label, async t => {
  const { h, path, action, pause, inspect, points, until } = await setup(t, config);
  const { context } = await pause();
  action('runToCursor', { path, line: 2, column: 1, context });
  assert.equal((await h.next('error')).text, message);
  const calls = await inspect();
  assert.deepEqual(calls.at(-1).breakpoints, []);
  assert.equal(calls.some(c => c.command === 'continue'), !!config.rejectContinue);
  assert.deepEqual(await points(), []);
  action('watch', { context, expression: 'current' });
  assert.equal((await until('watch')).item.value, 'Main');
  await h.stop('Error: ' + message);
});

test('stale frame and late binding never resume the new frame', async t => {
  const { h, path, action, pause, until, inspect } = await setup(t, { delayBind: true });
  const { context } = await pause();
  const location = { path, line: 2, column: 1, context };
  action('runToCursor', location);
  await until('output', u => u.text === 'Binding pending');
  action('frame', { id: 1, context });
  await until('stack', u => u.selected === 1);
  action('runToCursor', location);
  h.command('threaded.flush');
  await until('output', u => u.text === 'Requests flushed');
  await until('points');
  assert.deepEqual((await inspect()).map(c => c.breakpoints), [[{ line: 2 }], []]);
  await h.stop();
});

test('Jump to Cursor requires live support, cancels stale picks and accepts target ID zero', async t => {
  const { h, path, action, pause, emit, until, running, inspect } = await setup(t);
  const { context } = await pause(7);
  const jump = () => action('jumpToCursor', { path, line: 3, column: 7, context });
  assert.equal((await until('frameSupport')).jump, false);
  jump();
  emit('capabilities', { capabilities: { supportsGotoTargetsRequest: true } });
  await until('frameSupport', u => u.jump);
  assert.deepEqual(await inspect(), []);
  jump();
  const obsolete = await h.next('pick');
  emit('capabilities', { capabilities: { supportsGotoTargetsRequest: false } });
  assert.equal((await h.next('dismissPick')).requestId, obsolete.requestId);
  h.result(obsolete, 0);
  emit('capabilities', { capabilities: { supportsGotoTargetsRequest: true } });
  await until('frameSupport', u => u.jump);
  jump();
  const pick = await h.next('pick');
  assert.equal(pick.title, 'Jump to Cursor');
  assert.deepEqual(pick.items[1], { label: 'Second statement', description: 'Line 3:8', handle: 1 });
  h.result(pick, 1);
  await running();
  const calls = await inspect();
  assert.deepEqual(calls.map(c => c.command), ['gotoTargets', 'gotoTargets', 'goto']);
  assert.equal(calls[0].source.path, path);
  assert.deepEqual(calls[0].source.adapterData, { opaque: true });
  assert.equal(calls[0].line, 3);
  assert.equal(calls[0].column, 7);
  assert.deepEqual(calls.at(-1), { command: 'goto', threadId: 7, targetId: 0 });
  await h.stop();
});

test('Jump to Cursor uses the current editor command and sends a single valid target without a pick', async t => {
  const { h, path, pause, running, inspect } = await setup(t, { jump: true, destinations: [{ id: 9, label: 'line' }] });
  await pause();
  h.send({ type: 'document', path, text: 'ab', languageId: 'javascript', version: 1, active: true, dirty: false });
  h.send({ type: 'command', id: 'threaded.cursorCommand', args: ['debug.jumpToCursor'] });
  await running();
  assert.deepEqual((await inspect()).at(-1), { command: 'goto', threadId: 0, targetId: 9 });
  await h.stop();
});

test('no executable destination leaves the current frame paused', async t => {
  const { h, path, action, pause, inspect } = await setup(t, { jump: true, destinations: [] });
  const { context } = await pause();
  action('jumpToCursor', { path, context, line: 1, column: 2 });
  assert.match((await h.next('message')).text, /No executable code/);
  assert.deepEqual((await inspect()).map(c => c.command), ['gotoTargets']);
  await h.stop();
});

test('Run to Cursor and Jump to Cursor preserve session-owned source handles without opening disk labels', async t => {
  const { h, path, action, pause, running, inspect } = await setup(t, { jump: true, reference: 17, destinations: [{ id: 1, label: 'entry' }] });
  const stack = await pause();
  const doc = await h.next('virtualDocument');
  assert.equal(doc.uri, stack.frames[0].uri);
  h.result(doc);
  const target = { uri: doc.uri, context: stack.context, column: 2, line: 1 };
  action('jumpToCursor', { ...target, path, uri: doc.uri + '9' });
  action('jumpToCursor', target);
  await running();
  const second = await pause();
  h.result(await h.next('virtualDocument'));
  action('runToCursor', { ...target, context: second.context });
  await running();
  await pause();
  h.result(await h.next('virtualDocument'));
  const calls = await inspect();
  assert.deepEqual(calls.map(c => c.command), ['gotoTargets', 'goto', 'setBreakpoints', 'continue', 'setBreakpoints']);
  for (const call of calls.filter(c => c.source)) {
    assert.equal(call.source.sourceReference, 17);
    assert.deepEqual(call.source.adapterData, { opaque: true });
  }
  assert.deepEqual(calls[2].breakpoints, [{ line: 1, column: 2 }]);
  assert.deepEqual(calls.at(-1).breakpoints, []);
  await h.stop();
});

test('a user breakpoint at the destination is reused and never removed', async t => {
  const { h, path, action, pause, running, until, inspect, points } = await setup(t);
  action('toggle', { path, line: 2 });
  await until('points', u => u.points[0]?.verified);
  const { context } = await pause();
  action('runToCursor', { path, line: 2, column: 1, context });
  await running();
  await pause();
  for (const call of (await inspect()).filter(c => c.command === 'setBreakpoints')) {
    assert.deepEqual(call.breakpoints, [{ line: 2 }]);
  }
  assert.deepEqual(await points(), [[1, null]]);
  await h.stop();
});

test('Stop Debugging retires a pending cursor request and attempts to restore before disconnect', async t => {
  const { h, path, action, pause, until } = await setup(t, { delayBind: true });
  const { context } = await pause();
  action('runToCursor', { path, line: 2, column: 1, context });
  await until('output', u => u.text === 'Binding pending');
  action('stop');
  await until('state', u => u.status === 'idle');
  h.command('threaded.stoppedControls');
  const calls = await h.message();
  assert.deepEqual(calls.map(c => c.breakpoints), [[{ line: 2 }], []]);
  await h.stop();
});

test('a rejected jump and canceled or stale destination leave the selected thread paused', async t => {
  const { h, path, action, pause, until, inspect } = await setup(t, { jump: true, rejectJump: true });
  const { context } = await pause();
  const jump = () => action('jumpToCursor', { path, context, line: 1, column: 2 });
  jump();
  h.result(await h.next('pick'), 0, false);
  jump();
  h.result(await h.next('pick'), 1);
  assert.equal((await h.next('error')).text, 'Jump rejected');
  jump();
  const stale = await h.next('pick');
  action('frame', { id: 1, context });
  assert.equal((await h.next('dismissPick')).requestId, stale.requestId);
  h.result(stale, 1);
  const second = await until('stack', u => u.selected === 1);
  action('watch', { context: second.context, expression: 'current' });
  assert.equal((await until('watch')).item.value, 'Main');
  assert.deepEqual((await inspect()).filter(c => c.command === 'goto'), [{ command: 'goto', threadId: 0, targetId: 0 }]);
  await h.stop('Error: Jump rejected');
});
