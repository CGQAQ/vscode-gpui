import assert from 'node:assert/strict';
import test from 'node:test';
import { copyFileSync, mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const config = (name, options) => ({ name, request: 'launch', type: 'inline', ...options });
const pair = { name: 'Pair', configurations: ['Front', 'Back'] };

async function setup(t, options = {}) {
  const p = project(t);
  const folder = join(p.root, '.vscode');
  mkdirSync(folder);
  writeFileSync(join(folder, 'launch.json'), JSON.stringify({
    configurations: options.configs ?? ['Server', 'Front', 'Back'].map(name => config(name)),
    compounds: options.compounds ?? [pair],
  }));
  if (options.settings) writeFileSync(join(folder, 'settings.json'), JSON.stringify(options.settings));
  if (options.tasks) writeFileSync(join(folder, 'tasks.json'), JSON.stringify({ tasks: options.tasks }));
  if (options.counter) {
    copyFileSync('../examples/counter-debug/.vscode/launch.json', join(folder, 'launch.json'));
    writeFileSync(join(p.root, 'demo.counter'), 'add 2\nadd 3\nprint\n');
  }
  const h = await launch(t, p, resolve(options.counter ? '../examples/counter-debug' : 'test/inline-debug'));
  const action = (action, extra) => h.send({ type: 'debug', action, file: p.path, ...extra });
  const command = (id, ...args) => h.send({ type: 'command', id, args });
  const until = async (kind, match = () => true) => {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === kind && match(update)) return update;
    }
  };
  const running = (count, name) => until('sessions', u => u.sessions.length === count &&
    u.sessions.every(s => s.status === 'running') &&
    (!name || u.sessions.find(s => s.id === u.selected)?.name === name));
  const pick = async name => {
    const picker = await h.next('pick');
    const choice = picker.items.find(i => i.label === name);
    assert.ok(choice, 'Missing picker option ' + name);
    h.result(picker, choice.handle);
    return picker;
  };
  const start = name => {
    action('start');
    return pick(name);
  };
  const inspect = async () => {
    h.command('inline.inspectSessions');
    return h.message();
  };
  const idle = () => until('state', u => u.status === 'idle');
  return { h, action, command, until, running, pick, start, inspect, idle };
}

test('independent stdio launches restore the selected stack and do not resume the first program', async t => {
  const { h, action, command, until, pick, start, idle } = await setup(t, { counter: true });
  const count = async expected => {
    const { context } = await until('stack');
    const { items } = await until('variables', u => u.parent === 1);
    assert.equal(items[0].value, String(expected));
    return context;
  };
  await start('Debug Counter');
  const first = await count(0);
  action('next');
  await count(2);
  command('workbench.action.debug.selectandstart');
  await pick('Counter from ten');
  const { sessions: [a, b], selected } = await until('sessions', u =>
    u.sessions.length === 2 && u.sessions.every(s => s.status === 'paused'));
  assert.notEqual(a.group, b.group);
  assert.ok(first.startsWith(a.id + ':'));
  assert.equal(selected, b.id);
  assert.ok((await count(10)).startsWith(b.id + ':'));
  action('stop', { sessionId: a.id }); // stale toolbar action
  command('workbench.action.debug.continue');
  assert.ok((await count(2)).startsWith(a.id + ':'));
  h.command('counter.inspect');
  assert.equal((await h.message()).name, 'Debug Counter');
  command('workbench.action.debug.stop');
  await idle();
  await h.stop();
});

test('duplicate launch names remain distinct, active IDs and MRU survive focus and targeted stops', async t => {
  const { h, action, command, running, pick, start, inspect, idle } = await setup(t);
  await start('Server');
  const { selected: a } = await running(1);
  await start('Server');
  const { selected: b } = await running(2, 'Server (2)');
  await start('Server');
  const { selected: c } = await running(3, 'Server (3)');
  assert.deepEqual((await inspect()).map(s => s.name), ['Server', 'Server', 'Server']);
  command('workbench.action.debug.selectDebugSession');
  const menu = await pick('Server (2)');
  assert.equal(menu.title, 'Select Debug Session');
  assert.match(menu.items[2].description, /Active/);
  assert.equal((await running(3, 'Server (2)')).selected, b);
  command('inline.callDebugCommand', 'workbench.action.debug.focusProcess', { id: a });
  assert.deepEqual(await h.message(), { active: a });
  action('stop', { sessionId: a });
  assert.equal((await running(2, 'Server (2)')).selected, b);
  command('inline.stopSession', c);
  assert.equal((await running(1, 'Server (2)')).selected, b);
  action('stopAll');
  await idle();
  await h.stop();
});

test('two simultaneous extension launches each require approval and can await a peer adapter', async t => {
  const { h, command, running, pick, start, inspect, idle } = await setup(t);
  await start('Server');
  await running(1);
  command('inline.parallelStart', config('One', { waitForPeer: true }), config('Two', { waitForPeer: true }));
  assert.deepEqual((await pick('One')).items.map(i => i.label), ['One']);
  assert.deepEqual((await pick('Two')).items.map(i => i.label), ['Two']);
  const { sessions } = await running(3, 'Two');
  assert.equal(new Set(sessions.map(s => s.group)).size, 3);
  assert.deepEqual(await h.message(), [true, true]);
  assert.equal((await inspect()).find(s => s.active).name, 'Two');
  command('inline.stopAll');
  await idle();
  assert.deepEqual(await inspect(), []);
  await h.stop();
});

for (const stopAll of [true, false]) {
  test('compound peers end without closing a separate launch, stopAll=' + stopAll, async t => {
    const { h, action, running, start, inspect } = await setup(t, {
      compounds: [{ ...pair, stopAll }],
    });
    await start('Server');
    const { selected } = await running(1);
    await start('Pair');
    const { sessions: [server, front, back] } = await running(3, 'Front');
    assert.notEqual(server.group, front.group);
    assert.equal(front.group, back.group);
    action(stopAll ? 'stop' : 'stopGroup', { sessionId: front.id });
    assert.equal((await running(1, 'Server')).selected, selected);
    assert.deepEqual((await inspect()).map(s => s.name), ['Server']);
    await h.stop();
  });
}

test('a rejected compound startup rolls back only its own pending peers', async t => {
  const { h, start, running, inspect } = await setup(t, {
    configs: [config('Server'), config('Front', { failConfiguration: true }), config('Back', { holdLaunch: true })],
  });
  await start('Server');
  const { selected } = await running(1);
  await start('Pair');
  const error = await h.next('error');
  assert.match(error.text, /Configuration failed/);
  assert.equal((await running(1, 'Server')).selected, selected);
  assert.deepEqual((await inspect()).map(s => s.name), ['Server']);
  await h.stop('Error: ' + error.text);
});

test('late failure of a background launch keeps the current debugger and group alive', async t => {
  const { h, until, command, start, running } = await setup(t, {
    configs: [config('Server'), config('Front', { holdLaunch: true })],
  });
  await start('Front');
  const { selected: pending } = await until('sessions');
  await until('output', u => u.text === 'Holding launch');
  await start('Server');
  const { selected } = await until('sessions', u => u.sessions[1]?.status === 'running');
  command('inline.failLaunch', pending);
  const error = await h.next('error');
  assert.match(error.text, /Late rejection/);
  assert.equal((await running(1, 'Server')).selected, selected);
  await h.stop('Error: ' + error.text);
});

test('cancelling a child approval by stopping its parent cannot start an orphan adapter', async t => {
  const { h, action, command, running, start, inspect } = await setup(t);
  await start('Server');
  await running(1);
  await start('Front');
  const { selected } = await running(2);
  command('inline.startChild', 'Child', true);
  const picker = await h.next('pick');
  action('stop', { sessionId: selected });
  assert.equal((await h.next('dismissPick')).requestId, picker.requestId);
  h.result(picker, 0);
  assert.deepEqual(await h.message(), { started: false });
  await running(1, 'Server');
  assert.deepEqual((await inspect()).map(s => s.name), ['Server']);
  await h.stop();
});

for (const managed of [true, false]) {
  test('extension child exposes parentSession and honors lifecycleManagedByParent=' + managed, async t => {
    const { h, command, running, pick, start, inspect } = await setup(t);
    await start('Server');
    const { selected: root } = await running(1);
    await start('Front');
    const { selected: parent } = await running(2);
    command('inline.startChild', 'Child', managed);
    await pick('Child');
    assert.deepEqual(await h.message(), { started: true });
    const { selected: child } = await running(3);
    const current = (await inspect()).find(s => s.active);
    assert.equal(current.id, child);
    assert.equal(current.parent, parent);
    command('inline.stopSession', managed ? child : parent);
    if (managed) {
      assert.equal((await running(1)).selected, root);
      assert.deepEqual((await inspect()).map(s => s.name), ['Server']);
    } else {
      assert.equal((await running(2)).selected, child);
      assert.deepEqual((await inspect()).map(s => s.name), ['Server', 'Child']);
    }
    await h.stop();
  });
}

test('a stale session picker choice cannot start or focus a different session', async t => {
  const { h, command, pick, start, running, inspect } = await setup(t);
  await start('Server');
  const { selected: server } = await running(1);
  command('workbench.action.debug.selectDebugSession');
  await pick('Start a New Debug Session');
  await pick('Front');
  const { selected: front } = await running(2);
  command('inline.callDebugCommand', 'workbench.action.debug.selectDebugSession');
  const picker = await h.next('pick');
  command('inline.stopSession', front);
  await running(1, 'Server');
  h.result(picker, picker.items.find(row => row.label === 'Front').handle);
  assert.deepEqual(await h.message(), { active: server });
  assert.deepEqual((await inspect()).map(s => s.name), ['Server']);
  await h.stop();
});

test('Stop All cancels both an outstanding picker and queued extension launches', async t => {
  const { h, command, start, action, running, inspect, idle } = await setup(t);
  await start('Server');
  await running(1);
  command('inline.parallelStart', config('One'), config('Two'));
  const picker = await h.next('pick');
  action('stopAll');
  assert.equal((await h.next('dismissPick')).requestId, picker.requestId);
  h.result(picker, 0);
  assert.deepEqual(await h.message(), [false, false]);
  await idle();
  assert.deepEqual(await inspect(), []);
  await h.stop();
});

const task = (label, options) => ({ label, type: 'process', command: process.execPath, args: ['-v'], ...options });

test('declining a pre-launch task leaves an existing session active and usable', async t => {
  const { h, command, pick, start, running, inspect } = await setup(t, { tasks: [task('Compile')] });
  await start('Server');
  const { selected } = await running(1);
  command('inline.parallelStart', config('Second', { preLaunchTask: 'Compile' }));
  await pick('Second');
  const review = await h.next('taskConfirm');
  assert.equal(review.name, 'Compile');
  h.result(review, false, false);
  assert.deepEqual(await h.message(), [false]);
  assert.deepEqual(await inspect(), [{ id: selected, name: 'Server', active: true }]);
  await h.stop();
});

test('groups review their post tasks separately before unrelated sessions end', async t => {
  const { h, command, running, start, inspect } = await setup(t, {
    configs: [config('Server'), config('Front', { postDebugTask: 'First' }), config('Back', { postDebugTask: 'Second' })],
    tasks: [task('First'), task('Second')],
  });
  await start('Server');
  await running(1);
  await start('Front');
  const { selected: front } = await running(2);
  await start('Back');
  const { selected: back } = await running(3);
  command('inline.stopSession', front);
  const first = await h.next('taskConfirm');
  assert.equal(first.name, 'First');
  command('inline.stopSession', back);
  await running(1, 'Server');
  h.result(first, false, false);
  const second = await h.next('taskConfirm');
  assert.equal(second.name, 'Second');
  h.result(second, false, false);
  assert.deepEqual((await inspect()).map(s => s.name), ['Server']);
  await h.stop();
});

test('a watcher stays with its own group while another group reviews its post task', async t => {
  const { h, command, start, running, inspect } = await setup(t, {
    configs: [config('Front', { preLaunchTask: 'Watch' }), config('Back', { postDebugTask: 'Cleanup' }), config('Server')],
    tasks: [task('Watch', {
      isBackground: true,
      problemMatcher: { background: { activeOnStart: true, beginsPattern: '^begin$', endsPattern: '^ready$' } },
      args: ['-e', "console.log('ready'); setTimeout(() => process.exit(4),8000)"],
    }), task('Cleanup')],
  });
  await start('Front');
  h.result(await h.next('taskConfirm'), true);
  const { selected: front } = await running(1);
  await start('Back');
  const { selected: back } = await running(2);
  await start('Server');
  await running(3);
  command('inline.stopSession', back);
  await running(2, 'Server');
  const cleanup = await h.next('taskConfirm');
  assert.equal(cleanup.name, 'Cleanup');
  h.result(cleanup, true);
  for (;;) {
    const { event } = await h.next('task');
    if (event.op !== 'ended') continue;
    assert.equal(event.run, cleanup.run);
    assert.equal(event.code, 0);
    break;
  }
  command('inline.stopSession', front);
  await running(1, 'Server');
  for (;;) {
    const { event } = await h.next('task');
    if (event.op !== 'ended') continue;
    assert.equal(event.code, 0);
    break;
  }
  assert.deepEqual((await inspect()).map(s => s.name), ['Server']);
  await h.stop();
});

test('an adapter child inherits its parent type, is reviewed, and carries the original parent identity', async t => {
  const { h, command, pick, start, running, inspect } = await setup(t, { tasks: [task('Prepare child')] });
  await start('Server');
  const { selected: parent } = await running(1);
  command('inline.requestChild', { request: 'launch', configuration: {
    name: 'Worker', type: 'foreign', request: 'attach', osx: { type: 'foreign' }, preLaunchTask: 'Prepare child',
  } });
  const menu = await pick('Worker');
  assert.match(menu.items[0].description, /inline · launch/);
  const review = await h.next('taskConfirm');
  assert.equal(review.name, 'Prepare child');
  assert.deepEqual((await inspect()).map(s => s.name), ['Server']);
  h.result(review, true);
  assert.deepEqual(await h.message(), { success: true, supportsChildren: true });
  await running(2);
  assert.equal((await inspect()).find(s => s.name === 'Worker').parent, parent);
  await h.stop();
});

test('rejecting or cancelling DAP child requests keeps the parent running', async t => {
  const { h, command, start, running, inspect } = await setup(t);
  await start('Server');
  const { selected } = await running(1);
  command('inline.requestChild', { request: 'terminal', configuration: {} });
  assert.deepEqual(await h.message(), { success: false, message: 'Invalid child debug configuration', supportsChildren: true });
  command('inline.requestChild', { request: 'launch', configuration: {} });
  const menu = await h.next('pick');
  assert.equal(menu.items[0].label, 'Server');
  h.result(menu, undefined, false);
  assert.deepEqual(await h.message(), { success: false, message: 'Failed to start debugging', supportsChildren: true });
  assert.deepEqual(await inspect(), [{ id: selected, name: 'Server', active: true }]);
  await h.stop();
});

test('command call stack context stops only the named session and ignores a stale target', async t => {
  const { h, command, running, start, inspect } = await setup(t);
  await start('Server');
  const { selected: server } = await running(1);
  command('debug.startFromConfig', config('Client'));
  h.result(await h.next('pick'), 0);
  const { selected: client } = await running(2);
  for (let attempt = 0; attempt < 2; attempt++) {
    command('inline.callDebugCommand', 'workbench.action.debug.stop', null, { sessionId: server });
    assert.deepEqual(await h.message(), { active: client });
  }
  assert.deepEqual(await inspect(), [{ id: client, name: 'Client', active: true }]);
  await h.stop();
});

test('a call stack command continues a specific background thread without moving focus', async t => {
  const { h, command, start, until, inspect } = await setup(t, {
    configs: [config('Front', { watchFrames: true }), config('Back', { watchFrames: true })],
  });
  await start('Front');
  const { selected: front } = await until('sessions', u => u.sessions[0].status === 'paused');
  const { selected: thread } = await until('threads', u => u.selected != null);
  await start('Back');
  const { selected: back } = await until('sessions', u => u.sessions[1]?.status === 'paused');
  command('inline.callDebugCommand', 'workbench.action.debug.continue', null,
    { sessionId: front, threadId: 'thread:' + front + ':' + thread });
  assert.deepEqual(await h.message(), { active: back });
  const snapshot = await until('sessions', u => u.sessions[0].status === 'running');
  assert.equal(snapshot.sessions[1].status, 'paused');
  assert.equal((await inspect()).find(s => s.active).id, back);
  await h.stop();
});

test('a launching DAP adapter can wait for child approval without holding the picker', async t => {
  const { h, start, pick, running, inspect } = await setup(t, {
    configs: [config('Server', { awaitChild: { request: 'launch', configuration: { name: 'Worker' } } })],
  });
  await start('Server');
  await pick('Worker');
  const { sessions: [parent, child] } = await running(2, 'Worker');
  assert.equal(child.parent, parent.id);
  assert.equal((await inspect()).find(s => s.active).id, child.id);
  await h.stop();
});

test('separate consoles route delayed evaluations, adapter and extension output by session', async t => {
  const { h, action, command, start, running, until } = await setup(t);
  const output = async (session, text) => {
    const update = await until('output');
    assert.deepEqual(update, { kind: 'output', session, console: session, text });
  };
  await start('Server');
  const { selected: a } = await running(1);
  const first = await until('console', u => u.session === a);
  action('repl', { sessionId: a, context: first.context, expression: 'delay-console' });
  await output(a, '> delay-console');
  await output(a, 'Evaluation pending');
  await start('Front');
  const { selected: b, sessions } = await running(2);
  assert.deepEqual(sessions.map(s => s.console), [a, b]);
  const second = await until('console', u => u.session === b);
  command('inline.consoleOutput', a, 'Server listening');
  await output(a, 'Server listening');
  await output(a, 'delayed answer');
  command('inline.appendConsole', 'Extension message');
  await output(b, 'Extension message\n');
  action('repl', { sessionId: a, context: first.context, expression: 'stale' });
  action('repl', { sessionId: b, context: second.context, expression: 'current' });
  await output(b, '> current');
  await output(b, 'repl:original');
  await h.stop();
});

test('MergeWithParent shares a console across generations until the parent ends', async t => {
  const { h, action, command, start, running, pick, until } = await setup(t);
  await start('Server');
  const { selected: root } = await running(1);
  const child = async (name, count, merge) => {
    command('inline.startChild', name, false, merge);
    await pick(name);
    assert.deepEqual(await h.message(), { started: true });
    return running(count, name);
  };
  const { selected: worker } = await child('Worker', 2, true);
  const { selected: inner, sessions } = await child('Inner', 3, true);
  assert.deepEqual(sessions.map(s => s.console), [root, root, root]);
  const log = async (session, owner) => {
    command('inline.consoleOutput', session, 'Test');
    assert.deepEqual(await until('output'), { kind: 'output', session, console: owner, text: 'Test' });
  };
  await log(inner, root);
  await log(worker, root);
  command('inline.stopSession', root);
  const survivors = await until('sessions', u => u.sessions.length === 2);
  assert.deepEqual(survivors.sessions.map(s => s.console), [worker, worker]);
  await log(inner, worker);
  const separate = await child('Separate', 3, false);
  assert.deepEqual(separate.sessions.map(s => s.console), [worker, worker, separate.selected]);
  await log(separate.selected, separate.selected);
  action('focusConsole', { id: worker });
  assert.equal((await running(3, 'Inner')).selected, inner);
  action('repl', { sessionId: inner, context: (await until('console')).context, expression: 'test' });
  assert.deepEqual(await until('output'), { kind: 'output', session: inner, console: worker, text: '> test' });
  await h.stop();
});

for (const mode of [undefined, 'neverOpen', 'openOnSessionStart']) {
  test('debug.internalConsoleOptions and per-launch overrides, mode=' + mode, async t => {
    const { h, command, pick, action, idle } = await setup(t, { settings: { 'debug.internalConsoleOptions': mode } });
    const run = async (expected, override) => {
      command('inline.parallelStart', config('Client', { internalConsoleOptions: override }));
      await pick('Client');
      assert.deepEqual(await h.message(), [true]);
      command('workbench.debug.action.focusRepl');
      let reveals = 0;
      for (;;) {
        const { update } = await h.next('debug');
        if (update.kind === 'revealConsole') reveals++;
        if (update.kind === 'focusConsole') break;
      }
      assert.equal(reveals, Number(expected));
      action('stopAll');
      await idle();
    };
    await run(mode !== 'neverOpen');
    await run(mode === 'openOnSessionStart');
    await run(true, 'openOnSessionStart');
    await run(false, 'neverOpen');
    await h.stop();
  });
}

test('debug.console.closeOnEnd hides the panel only after the final session', async t => {
  const { h, action, start, running } = await setup(t, { settings: { 'debug.console.closeOnEnd': true } });
  await start('Front');
  await running(1);
  await start('Back');
  await running(2);
  action('stop');
  let hides = 0;
  for (;;) {
    const { update } = await h.next('debug');
    if (update.kind === 'hideConsole') hides++;
    if (update.kind === 'sessions' && update.sessions.length === 1) {
      assert.equal(hides, 0);
      action('stopAll');
      break;
    }
  }
  for (;;) {
    const { update } = await h.next('debug');
    if (update.kind === 'hideConsole') hides++;
    if (update.kind === 'state' && update.status === 'idle') break;
  }
  assert.equal(hides, 1);
  await h.stop();
});

test('concurrent pre-launch watchers stop only with their owning sessions', async t => {
  const { h, command, start, running, idle } = await setup(t, {
    configs: ['A', 'B'].map(name => config(name, { preLaunchTask: 'Watch ' + name })),
    tasks: ['A', 'B'].map(name => task('Watch ' + name, {
      isBackground: true,
      problemMatcher: { background: { activeOnStart: true, beginsPattern: '^begin$', endsPattern: '^ready$' } },
      args: ['-e', "console.log('ready'); setTimeout(() => process.exit(4), 8000)"],
    })),
  });
  const sessions = [];
  for (const name of ['A', 'B']) {
    await start(name);
    const review = await h.next('taskConfirm');
    assert.equal(review.name, 'Watch ' + name);
    h.result(review, true);
    const { selected } = await running(sessions.length + 1);
    sessions.push({ id: selected, run: review.run });
  }
  assert.notEqual(sessions[0].run, sessions[1].run);
  for (const { id, run } of sessions) {
    command('inline.stopSession', id);
    for (;;) {
      const { event } = await h.next('task');
      if (event.op === 'started') assert.equal(event.repeatable, false);
      if (event.op !== 'ended') continue;
      assert.equal(event.run, run);
      assert.equal(event.code, 0);
      break;
    }
  }
  await idle();
  await h.stop();
});
