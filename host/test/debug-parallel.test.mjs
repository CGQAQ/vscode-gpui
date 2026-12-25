import assert from 'node:assert/strict';
import test from 'node:test';
import { copyFileSync, mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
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
  return { h, action, command, until, running, pick, start, inspect, idle, path: p.path };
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

test('a stdio run ignores stop-on-entry and breakpoint bindings without deleting editor breakpoints', async t => {
  const { h, action, path, pick, start, idle, until } = await setup(t, { counter: true });
  const program = join(dirname(path), 'demo.counter');
  action('toggle', { path: program, line: 2 });
  action('run');
  await pick('Debug Counter');
  const output = [];
  for (;;) {
    const { update } = await h.next('debug');
    if (update.kind === 'output') output.push(update.text);
    if (update.kind !== 'state') continue;
    assert.notEqual(update.status, 'paused');
    if (update.status === 'idle') break;
  }
  assert.ok(output.includes('5\n'), JSON.stringify(output));
  await start('Debug Counter');
  await until('state', u => u.status === 'paused' && u.reason === 'entry');
  action('continue');
  await until('state', u => u.status === 'paused' && u.reason === 'breakpoint');
  action('stop');
  await idle();
  await h.stop();
});

test('duplicate launch names remain distinct, active IDs and MRU survive focus and targeted stops', async t => {
  const { h, action, command, running, pick, start, inspect, idle } = await setup(t);
  await start('Server');
  const { selected: a } = await running(1);
  await start('Server');
  assert.match((await pick('Start Another Instance')).title, /Server is already running/);
  const { selected: b } = await running(2, 'Server (2)');
  await start('Server');
  await pick('Start Another Instance');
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

test('a disposed adapter factory cancels a pending duplicate launch and preserves the running session', async t => {
  const { h, action, running, start, inspect, idle } = await setup(t);
  await start('Server');
  const { selected } = await running(1);
  await start('Server');
  const duplicate = await h.next('pick');
  h.command('inline.dropFactory');
  assert.deepEqual(await h.message(), { disposed: true });
  h.result(duplicate, 0);
  const error = await h.next('error');
  assert.match(error.text, /No debug adapter is registered for inline/);
  assert.deepEqual((await inspect()).map(s => s.id), [selected]);
  action('stopAll');
  await idle();
  await h.stop('Error: ' + error.text);
});

test('duplicate warnings precede task review, can be cancelled and honor config and extension starts', async t => {
  const { h, command, start, running, pick, inspect } = await setup(t, { tasks: [task('Prepare')] });
  await start('Server');
  const { selected } = await running(1);
  command('inline.callDebugCommand', 'workbench.action.debug.start', { config: config('Server', { preLaunchTask: 'Prepare' }) });
  await pick('Server');
  await pick('Cancel');
  assert.deepEqual(await h.message(), { active: selected });
  assert.deepEqual(await inspect(), [{ id: selected, name: 'Server', active: true }]);
  command('workbench.action.debug.start', { config: config('Server', { suppressMultipleSessionWarning: true }) });
  await pick('Server');
  await running(2, 'Server (2)');
  command('inline.parallelStart', config('Server'));
  await pick('Server');
  assert.deepEqual(await h.message(), [true]);
  await running(3, 'Server (3)');
  await h.stop();
});

test('Stop All dismisses an outstanding duplicate warning and a late answer cannot leak a new session', async t => {
  const { h, action, running, start, idle, inspect } = await setup(t);
  await start('Server');
  await running(1);
  await start('Server');
  const duplicate = await h.next('pick');
  assert.match(duplicate.title, /already running/);
  action('stopAll');
  assert.equal((await h.next('dismissPick')).requestId, duplicate.requestId);
  h.result(duplicate, 0);
  await idle();
  assert.deepEqual(await inspect(), []);
  await start('Server');
  await running(1, 'Server');
  assert.equal((await inspect()).length, 1);
  await h.stop();
});

test('compact children replace their wrapper in the picker without changing API or stop identity', async t => {
  const { h, command, running, start, pick, inspect } = await setup(t);
  await start('Server');
  const { selected: root } = await running(1);
  command('inline.startChild', 'Worker', false, true, {
    compact: true, suppressDebugView: true, suppressDebugToolbar: true, suppressDebugStatusbar: true,
  });
  await pick('Worker');
  assert.deepEqual(await h.message(), { started: true });
  const { selected, sessions: [parent, child] } = await running(2, 'Worker');
  assert.equal(child.parent, root);
  assert.equal(child.console, root);
  for (const key of ['compact', 'suppressDebugView', 'suppressDebugToolbar', 'suppressDebugStatusbar']) {
    assert.equal(parent[key], false);
    assert.equal(child[key], true);
  }
  command('inline.launchDetails');
  const { args } = await h.message();
  assert.equal(args.compact, undefined);
  assert.equal(args.suppressDebugView, undefined);
  command('inline.callDebugCommand', 'workbench.action.debug.focusProcess', { id: root });
  assert.deepEqual(await h.message(), { active: root });
  command('workbench.action.debug.selectDebugSession');
  const menu = await pick('Worker');
  assert.deepEqual(menu.items.map(i => i.label), ['Worker', 'Start a New Debug Session']);
  assert.equal(menu.items[0].group, 'Server');
  assert.doesNotMatch(menu.items[0].description, /Server/);
  assert.equal((await running(2, 'Worker')).selected, selected);
  assert.equal((await inspect()).find(s => s.active).parent, root);
  command('inline.stopSession', root);
  const survivor = (await running(1, 'Worker')).sessions[0];
  assert.equal(survivor.parent, undefined);
  assert.equal(survivor.console, selected);
  command('workbench.action.debug.selectDebugSession');
  assert.equal((await pick('Worker')).items[0].group, undefined);
  await h.stop();
});

test('Run Without Debugging reaches providers and DAP, skips breakpoints and is inherited unless overridden', async t => {
  const options = { exceptionCaps: {
    supportsFunctionBreakpoints: true, exceptionBreakpointFilters: [{ filter: 'error', label: 'Errors', default: true }],
  } };
  const { h, command, path, running, pick, action } = await setup(t, { configs: [config('Server', options)] });
  const check = async (count, noDebug) => {
    const { sessions } = await running(count);
    assert.equal(sessions.at(-1).noDebug, noDebug);
    command('inline.launchDetails');
    const { args, ...bindings } = await h.message();
    assert.equal(!!args.noDebug, noDebug);
    assert.equal(!!args.resolvedNoDebug, noDebug);
    const expected = noDebug ? 0 : 1;
    assert.deepEqual(bindings, { sourceBindings: expected, functionBindings: expected, exceptions: expected });
  };
  action('toggle', { path, line: 1 });
  action('function', { field: 'functionName', value: 'main' });
  action('run');
  await pick('Server');
  await check(1, true);
  for (const [name, count, override] of [['Worker', 2, {}], ['Debug', 3, { noDebug: false }]]) {
    command('inline.startChild', name, false, false, override, options);
    await pick(name);
    assert.deepEqual(await h.message(), { started: true });
    await check(count, count === 2);
  }
  await h.stop();
});

test('run and debug command variants apply noDebug to every member in a compound', async t => {
  const { h, command, action, idle, pick, running } = await setup(t);
  for (const [id, ...args] of [['workbench.action.debug.run'], ['workbench.action.debug.start', { noDebug: true }],
    ['workbench.action.debug.selectandstart', null, { noDebug: true }]]) {
    command(id, ...args);
    await pick('Pair');
    const { sessions } = await running(2);
    assert.deepEqual(sessions.map(s => s.noDebug), [true, true]);
    action('stopAll');
    await idle();
  }
  await h.stop();
});

test('a configuration in a command fills in the chosen one, and only a shortcut of the user starts it without a question', async t => {
  const { h, command, running, pick, inspect } = await setup(t);
  const id = 'workbench.action.debug.start';
  // The type comes from the first configuration of the file.
  h.send({ type: 'command', id, args: [{ config: { name: 'Mine' }, noDebug: true }], written: true });
  const { sessions } = await running(1, 'Mine');
  assert.equal(sessions[0].noDebug, true);
  command(id, { config: { name: 'Other' } });
  await pick('Other');
  await running(2, 'Other');
  // An extension can't say that the user wrote it.
  command('inline.callDebugCommand', id, { config: { name: 'Third' }, written: true }, { written: true });
  await pick('Third');
  await running(3, 'Third');
  assert.deepEqual((await h.message()).active, (await inspect()).find(s => s.name === 'Third').id);
  await h.stop();
});

for (const mode of [undefined, 'neverOpen', 'openOnSessionStart', 'openOnFirstSessionStart']) {
  test('debug.openDebug respects launch, breakpoint, suppression and noDebug, mode=' + mode, async t => {
    const { h, command, pick, action, idle } = await setup(t, { settings: { 'debug.openDebug': mode } });
    for (const [i, options] of [{}, {}, { suppressDebugView: true }, { noDebug: true }].entries()) {
      command('inline.startChild', 'Client', false, false, options);
      await pick('Client');
      assert.deepEqual(await h.message(), { started: true });
      command('inline.loaded', 'stopWithInfo', { event: { threadId: 17, reason: 'breakpoint' } });
      let reveals = 0;
      for (;;) {
        const { update } = await h.next('debug');
        if (update.kind === 'revealDebugView') reveals++;
        if (update.kind !== 'state') continue;
        if (update.status === 'running') {
          assert.equal(reveals, Number(i < 2 && (mode === 'openOnSessionStart' || (!i && mode === 'openOnFirstSessionStart'))));
          reveals = 0;
        }
        if (update.status === 'paused') break;
      }
      assert.equal(reveals, Number(i < 2 && mode === undefined));
      action('stopAll');
      await idle();
    }
    await h.stop();
  });
}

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

for (const shows of [false, true]) {
  test('the toolbar has sub-sessions only with debug.showSubSessionsInToolBar=' + shows, async t => {
    const { h, action, command, running, pick, start, inspect } = await setup(t, { settings: { 'debug.showSubSessionsInToolBar': shows } });
    await start('Server');
    const { selected: server } = await running(1);
    await start('Front');
    const { selected: parent } = await running(2);
    command('inline.startChild', 'Child', true);
    await pick('Child');
    await h.message();
    const { selected: child, sessions } = await running(3);
    assert.equal(sessions.find(s => s.id === child).parent, parent);
    action('selectSession', { isToolbar: true });
    const picker = await h.next('pick');
    const names = picker.items.map(item => item.label);
    assert.deepEqual(names, ['Server', 'Front', ...shows ? ['Child'] : [], 'Start a New Debug Session']);
    assert.deepEqual(picker.items.filter(item => item.description?.startsWith('Active')).map(item => item.label), [shows ? 'Child' : 'Front']);
    h.result(picker, 0);
    for (;;) if ((await running(3)).selected === server) break;
    // The list of all sessions has every one.
    action('selectSession');
    await pick('Child');
    for (;;) if ((await running(3)).selected === child) break;
    action('stop');
    await running(shows ? 2 : 1);
    assert.deepEqual((await inspect()).map(s => s.name), shows ? ['Server', 'Front'] : ['Server']);
    await h.stop();
  });
}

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
      problemMatcher: { pattern: '$gcc', background: { activeOnStart: true, beginsPattern: '^begin$', endsPattern: '^ready$' } },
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
  const output = async (session, text, extra = { stream: 'stdout', styled: true }) => {
    const update = await until('output');
    assert.deepEqual(update, { kind: 'output', session, console: session, text, ...extra });
  };
  await start('Server');
  const { selected: a } = await running(1);
  const first = await until('console', u => u.session === a);
  action('repl', { sessionId: a, context: first.context, expression: 'delay-console' });
  await output(a, 'delay-console', { input: true });
  await output(a, 'Evaluation pending');
  await start('Front');
  const { selected: b, sessions } = await running(2);
  assert.deepEqual(sessions.map(s => s.console), [a, b]);
  const second = await until('console', u => u.session === b);
  command('inline.consoleOutput', a, 'Server listening');
  await output(a, 'Server listening');
  await output(a, 'delayed answer', { value: true, reference: 0, expression: 'delay-console' });
  command('inline.appendConsole', 'Extension message');
  await output(b, 'Extension message\n');
  action('repl', { sessionId: a, context: first.context, expression: 'stale' });
  action('repl', { sessionId: b, context: second.context, expression: 'current' });
  await output(b, 'current', { input: true });
  await output(b, 'repl:original', { value: true, reference: 2, expression: 'current' });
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
    assert.deepEqual(await until('output'), { kind: 'output', session, console: owner, text: 'Test', stream: 'stdout', styled: true });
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
  assert.deepEqual(await until('output'), { kind: 'output', session: inner, console: worker, text: 'test', input: true });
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
      problemMatcher: { pattern: '$gcc', background: { activeOnStart: true, beginsPattern: '^begin$', endsPattern: '^ready$' } },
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

test('extension renames a background session without stealing focus or changing launch configuration', async t => {
  const { h, start, command, running, until, inspect } = await setup(t);
  await start('Front');
  const front = (await running(1)).selected;
  h.command('inline.scope');
  assert.equal((await h.message()).resolvedScope, 'project');
  h.command('inline.dropConfiguration');
  assert.equal(await h.message(), 'configuration disposed');
  await start('Back');
  const back = (await running(2, 'Back')).selected;
  h.command('inline.scope');
  assert.equal((await h.message()).resolvedScope, undefined);

  command('inline.rename', front, 'Back');
  const renamed = await until('sessions', u => u.sessions.some(s => s.name === 'Back (2)'));
  assert.equal(renamed.selected, back);
  assert.deepEqual(renamed.sessions.map(s => [s.id, s.name]), [[front, 'Back (2)'], [back, 'Back']]);
  assert.deepEqual(await inspect(), [
    { id: front, name: 'Back', active: false }, { id: back, name: 'Back', active: true },
  ]);
  command('inline.rename', back, 'Service');
  assert.equal((await running(2, 'Service')).selected, back);
  h.command('inline.scope');
  assert.equal((await h.message()).name, 'Back');
  await h.stop();
});
