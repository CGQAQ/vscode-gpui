import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileUri, launch, project } from './helpers.mjs';

const config = name => ({ name, request: 'launch', type: 'inline', program: '${workspaceFolder}/test.js' });
const pair = { name: 'Pair', configurations: ['Front', 'Back'] };

async function start(t, p, path = 'test/inline-debug') {
  const h = await launch(t, p, resolve(path));
  const action = (action, args) => h.send({ type: 'debug', action, file: p.path, ...args });
  const until = async (kind, matches = () => true) => {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === kind && matches(update)) return update;
    }
  };
  const both = status => until('sessions', u => u.sessions.length === 2 && u.sessions.every(s => s.status === status));
  const choose = async () => {
    action('start', { browses: true });
    const picker = await h.next('pick');
    const item = picker.items.find(c => c.label === 'Pair');
    assert.match(item.description, /Compound/);
    h.result(picker, item.handle);
  };
  const inspect = async () => {
    h.command('inline.sessions');
    return (await h.message()).sort((a, b) => a.name.localeCompare(b.name));
  };
  return { h, action, choose, until, both, inspect };
}

async function fixture(t, compound = {}, configs = pair.configurations.map(config), path) {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/launch.json'), JSON.stringify({
    configurations: configs, compounds: [{ ...pair, ...compound }],
  }));
  return { p, ...await start(t, p, path) };
}

test('independent stdio adapters share frame IDs but keep stacks, control, verification and values separate', async t => {
  const configs = pair.configurations.map((name, i) => ({
    name, request: 'launch', type: 'counter', initialValue: i * 10,
    program: '${workspaceFolder}/' + name + '.counter', stopOnEntry: true,
  }));
  const { p, h, action, choose, until, both } = await fixture(t, {}, configs, '../examples/counter-debug');
  const path = join(p.root, 'Front.counter');
  for (const { name } of configs) writeFileSync(join(p.root, name + '.counter'), 'add 2\nadd 3\nprint\n');
  const value = async expected => {
    const row = await until('variables', u => u.parent === 1);
    assert.equal(row.items[0].value, String(expected));
  };
  action('toggle', { path, line: 3 });
  await choose();
  const { sessions: [front, back], selected } = await both('paused');
  assert.notEqual(front.id, back.id);
  // The one that stops first is in front.
  if (selected !== front.id) {
    assert.equal(selected, back.id);
    action('focus', { id: front.id });
    await until('stack', u => u.context.startsWith(front.id + ':'));
  }
  action('next', { sessionId: front.id });
  await until('state', u => u.reason === 'step');
  await value(2);
  // The other program can't stop there. One that can is enough.
  action('focus', { id: back.id });
  const { points } = await until('points');
  assert.equal(points[0].verified, true);
  const stack = await until('stack');
  assert.ok(stack.context.startsWith(back.id + ':'));
  assert.equal(stack.frames[0].path, join(p.root, 'Back.counter'));
  await value(10);
  // A delayed keypress for Front must not step Back.
  action('next', { sessionId: front.id });
  action('next', { sessionId: back.id });
  await until('state', u => u.reason === 'step');
  await value(12);
  h.command('counter.inspect');
  assert.deepEqual(await h.message(), { name: 'Back', frame: 7, value: 12, breakpoints: 1 });
  action('stop');
  await until('state', u => u.name === 'Front' && u.status === 'paused');
  await value(2);
  action('continue');
  await until('state', u => u.reason === 'breakpoint');
  await value(5);
  action('stop');
  await until('state', u => u.status === 'idle');
  await h.stop();
});

test('parallel inline launch, capability changes and adapter breakpoint IDs stay session-scoped', async t => {
  const { h, action, choose, until, both, inspect } = await fixture(t, {},
    pair.configurations.map(name => ({ ...config(name), waitForPeer: true })));
  action('function', { field: 'functionName', value: 'main' });
  await choose();
  const { sessions: [front, back] } = await both('running');
  h.command('inline.enableFunctions');
  await until('points', u => u.functions[0]?.verified);
  let [second, first] = await inspect();
  assert.equal(first.active, true);
  assert.deepEqual(first.protocol, { id: 0, verified: true });
  assert.deepEqual(second.requests, []);
  assert.match(second.protocol.message, /^Function breakpoints not supported/);
  action('focus', { id: back.id });
  await until('state', u => u.name === 'Back');
  h.command('inline.enableFunctions');
  await until('points', u => u.functions[0]?.verified);
  h.command('inline.unbindFunction');
  // The other program still has it.
  await until('points', u => u.functions[0]?.verified && !u.functions[0].message);
  [second, first] = await inspect();
  assert.equal(first.protocol.verified, true);
  assert.equal(second.protocol.verified, false);
  assert.equal(second.active, true);
  action('function', { field: 'functionName', value: 'second' });
  await until('points', u => u.functions[1]?.verified);
  for (const session of await inspect()) {
    assert.deepEqual(session.requests.at(-1), [{ name: 'main' }, { name: 'second' }]);
  }
  h.command('inline.stopBackground');
  const update = await until('sessions', u => u.sessions.length === 1);
  assert.equal(update.selected, back.id);
  assert.notEqual(update.selected, front.id);
  assert.equal((await inspect()).length, 1);
  h.command('inline.stopAll');
  await until('state', u => u.status === 'idle');
  assert.deepEqual(await inspect(), []);
  await h.stop();
});

test('workspace compounds resolve folder-qualified targets, providers and paths, then stop both peers', async t => {
  const p = project(t);
  const file = join(p.dir, 'Team.code-workspace');
  const folders = [{ name: 'A', path: p.root }, { name: 'B', path: join(p.dir, 'engine') }];
  for (const { path } of folders) {
    mkdirSync(join(path, '.vscode'), { recursive: true });
    writeFileSync(join(path, '.vscode/launch.json'), JSON.stringify({ configurations: [config('Shared')] }));
  }
  const refs = folders.map(({ name: folder }) => ({ folder, name: 'Shared' }));
  writeFileSync(file, JSON.stringify({ folders, launch: { compounds: [{ ...pair, configurations: refs, stopAll: true }] } }));
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(folders), CODE_GPUI_WORKSPACE_FILE: file };
  const { h, action, choose, until, both, inspect } = await start(t, p);
  await choose();
  const { sessions } = await both('running');
  assert.deepEqual(sessions.map(s => s.name), ['Shared (A)', 'Shared (B)']);
  const details = await inspect();
  for (const { name, path } of folders) {
    const session = details.find(s => s.folder === name);
    assert.equal(session.scope, name);
    assert.equal(session.program, join(path, 'test.js'));
  }
  action('stop');
  await until('state', u => u.status === 'idle');
  assert.deepEqual(await inspect(), []);
  await h.stop();
});

test('a transient data ID never transfers to another instance of the same debugger', async t => {
  const { h, action, choose, until, both } = await fixture(t, {},
    pair.configurations.map(name => ({ ...config(name), watchFrames: true })));
  await choose();
  const { sessions: [front, back] } = await both('paused');
  action('frame', { id: 1 });
  const { context } = await until('stack', u => u.selected === 1);
  await until('variables', u => u.parent === 1);
  h.command('inline.enableData');
  await until('dataSupport', u => u.supported);
  action('dataInfo', { context, name: 'x', parent: 1 });
  await until('points', u => u.data[0]?.verified);
  action('focus', { id: back.id });
  await until('points', u => u.data.length === 0);
  await until('state', u => u.name === 'Back');
  await until('variables', u => u.parent === 1);
  h.command('inline.enableData');
  await until('dataSupport', u => u.supported);
  await until('points', u => !u.data.length);
  h.command('inline.data');
  const info = await h.message();
  assert.equal(info.protocol, undefined);
  assert.deepEqual(info.requests.flat(), []);
  action('focus', { id: front.id });
  await until('points', u => u.data[0]?.verified);
  action('stopAll');
  await until('state', u => u.status === 'idle');
  await h.stop();
});

test('compound task approval precedes member tasks and all adapters', async t => {
  const { p, h, choose, both, action, until } = await fixture(t, { preLaunchTask: 'Setup' }, [
    { ...config('Front'), preLaunchTask: 'Build', postDebugTask: 'Cleanup' }, config('Back'),
  ]);
  const tasks = ['Setup', 'Build', 'Cleanup'].map(label =>
    ({ label, type: 'process', command: process.execPath, args: ['-v'] }));
  writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({ tasks }));
  await choose();
  for (const name of ['Setup', 'Build']) {
    const approval = await h.next('taskConfirm');
    assert.equal(approval.name, name);
    h.result(approval, true);
  }
  await both('running');
  action('stopAll');
  await until('state', u => u.status === 'idle');
  const approval = await h.next('taskConfirm');
  assert.equal(approval.name, 'Cleanup');
  h.result(approval, false, false);
  await h.stop();
});

for (const [configurations, message] of [
  [['Front', 'Missing'], /Could not find launch configuration 'Missing' in the workspace\./],
  [['Front', { name: 'Back', folder: 'other' }], /Can not find folder with name 'other' for configuration 'Back' in compound 'Pair'\./],
]) {
  test('invalid compound rejected before launch: ' + JSON.stringify(configurations), async t => {
    const { h, choose } = await fixture(t, { configurations });
    await choose();
    const error = await h.next('error');
    assert.match(error.text, message);
    await h.stop('Error: ' + error.text);
  });
}

test('adapter launch failure rolls back peers and permits a fresh run', async t => {
  const { p, h, choose, action, until } = await fixture(t, {}, [
    { type: 'counter', name: 'Front', request: 'launch', program: '${workspaceFolder}/demo.counter', stopOnEntry: true },
    { type: 'counter', name: 'Back', request: 'attach', program: '${workspaceFolder}/demo.counter' },
  ], '../examples/counter-debug');
  writeFileSync(join(p.root, 'demo.counter'), 'add 1\n');
  await choose();
  await h.refused(/Unsupported request: attach/);
  await until('state', u => u.status === 'idle');
  action('start', { wanted: { name: 'Front', folder: fileUri(p.root) } });
  await until('stack');
  h.command('counter.inspect');
  assert.equal((await h.message()).name, 'Front');
  await h.stop();
});

test('a named extension request can resolve unique cross-folder members after approval', async t => {
  const p = project(t);
  const file = join(p.dir, 'Team.code-workspace');
  const folders = [{ name: 'A', path: p.root }, { name: 'B', path: join(p.dir, 'engine') }];
  for (const { name, path } of folders) {
    mkdirSync(join(path, '.vscode'), { recursive: true });
    writeFileSync(join(path, '.vscode/launch.json'), JSON.stringify({
      configurations: [config(name)],
      compounds: name === 'B' ? [{ name: 'Launch', configurations: ['A', 'B'] }] : [],
    }));
  }
  writeFileSync(file, JSON.stringify({ folders }));
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(folders), CODE_GPUI_WORKSPACE_FILE: file };
  const { h, both, inspect } = await start(t, p);
  h.command('inline.startTaskLaunch');
  await both('running');
  assert.deepEqual(await h.message(), { started: true, active: true });
  assert.deepEqual((await inspect()).map(s => s.folder), ['A', 'B']);
  await h.stop();
});

test('stopAll is for the user, not for a program that ends by itself', async t => {
  const configurations = ['Front', 'Back', 'Other'];
  const { h, action, choose, until, inspect } = await fixture(t, { stopAll: true, configurations }, [
    config('Front'), { ...config('Back'), terminateImmediately: true }, config('Other'),
  ]);
  await choose();
  await until('sessions', u => u.sessions.length === 2 && u.sessions.every(s => s.status === 'running'));
  assert.deepEqual((await inspect()).map(s => s.name), ['Front', 'Other']);
  action('stop');
  await until('state', u => u.status === 'idle');
  assert.deepEqual(await inspect(), []);
  await h.stop();
});

for (const [mode, message] of [
  // Depending on the OS the closed stdout can fire an error before exit.
  ['exitOnInitialize', /exited with code 23|Debug adapter: read error/],
  ['failConfiguration', /Configuration failed/],
]) {
  test('unexpected ' + mode + ' rolls back a pending peer before immediate restart', async t => {
    const { p, h, action, choose, until, inspect } = await fixture(t, { stopAll: false }, [
      { ...config('Front'), [mode]: true }, { ...config('Back'), holdLaunch: true },
    ]);
    await choose();
    const error = await h.next('error');
    assert.match(error.text, message);
    writeFileSync(join(p.root, '.vscode/launch.json'), JSON.stringify({ configurations: [config('Retry')] }));
    action('start');
    await until('state', u => u.name === 'Retry' && u.status === 'running');
    assert.deepEqual((await inspect()).map(s => s.name), ['Retry']);
    await h.stop('Error: ' + error.text);
  });
}

test('stopping one launching member preserves its peer and a later peer failure remains observable', async t => {
  const { p, h, action, choose, until, inspect } = await fixture(t, { stopAll: false },
    pair.configurations.map(name => ({ ...config(name), holdLaunch: true })));
  await choose();
  for (let i = 0; i < 2; i++) await until('output', u => u.text.includes('Holding launch'));
  action('stop');
  await until('state', u => u.name === 'Back' && u.status === 'starting');
  assert.deepEqual((await inspect()).map(s => s.name), ['Back']);
  h.command('inline.failLaunch');
  await h.refused(/Late rejection/);
  writeFileSync(join(p.root, '.vscode/launch.json'), JSON.stringify({ configurations: [config('Retry')] }));
  action('start');
  await until('state', u => u.name === 'Retry' && u.status === 'running');
  assert.deepEqual((await inspect()).map(s => s.name), ['Retry']);
  await h.stop();
});
