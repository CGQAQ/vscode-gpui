import assert from 'node:assert/strict';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

function configure(folder, tasks, inputs) {
  mkdirSync(join(folder, '.vscode'), { recursive: true });
  writeFileSync(join(folder, '.vscode/tasks.json'), JSON.stringify({ tasks, inputs }));
}

async function choose(h, row = 0) {
  h.send({ type: 'task', op: 'pick' });
  assert.equal((await h.take(row)).placeholder, 'Select the task to run');
}

async function finish(h) {
  let output = '';
  for (;;) {
    const { event } = await h.next('task');
    if (event.op === 'output') output += event.text;
    if (event.op === 'ended') {
      assert.equal(event.code, 0, event.error);
      return output.trim();
    }
  }
}

const echo = (label, ...args) => ({
  label, type: 'process', command: process.execPath,
  args: ['-e', 'console.log(JSON.stringify(process.argv.slice(1)))', '--', ...args],
});
const text = { id: 'text', type: 'promptString', description: 'Message', default: 'hello' };
const target = { id: 'target', type: 'pickString', description: 'Target',
  options: ['prod', { label: 'Development', value: 'dev' }], default: 'dev' };

test('Task inputs are shared across dependencies and fully resolved before any command review', async t => {
  const p = project(t);
  const marker = join(p.root, '.vscode', 'ran');
  const value = 'sample ${env:HOME} ${input:target}';
  configure(p.root, [
    { label: 'prepare', type: 'process', hide: true, command: '${input:node}',
      args: ['-e', "require('node:fs').writeFileSync('ran', ''); console.log(process.env.TEXT)", '${input:text}'],
      options: { cwd: '${input:directory}', env: { TEXT: '${input:text}' } } },
    { ...echo('build', '${input:text}', '${input:target}:${input:target}'), dependsOn: 'prepare' },
  ], [text, target, { id: 'unused', type: 'command' },
    { id: 'directory', type: 'promptString', default: '.vscode' },
    { id: 'node', type: 'promptString', default: process.execPath }]);
  const h = await launch(t, p);
  await choose(h);
  const directory = await h.next('pick');
  assert.equal(directory.initialValue, '.vscode');
  h.result(directory, directory.initialValue);
  const message = await h.next('pick');
  assert.match(message.title, /Message/);
  assert.equal(message.initialValue, 'hello');
  h.result(message, value);
  h.result(await h.next('pick'), process.execPath);
  const pick = await h.next('pick');
  assert.deepEqual(pick.items, [
    { handle: 0, label: 'Development: dev', description: '(Default)' }, { handle: 1, label: 'prod' },
  ]);
  h.result(pick, 0);
  const first = await h.next('taskConfirm');
  assert.equal(first.command[0], process.execPath);
  assert.equal(first.command.at(-1), value);
  assert.equal(first.cwd, join(p.root, '.vscode'));
  assert.deepEqual(first.environment, ['TEXT']);
  h.result(first, true);
  const second = await h.next('taskConfirm');
  assert.deepEqual(second.command.slice(-2), [value, 'dev:dev']);
  assert.equal(existsSync(marker), false);
  h.result(second, true);
  const output = (await finish(h)).split('\n');
  assert.ok(output.includes(value));
  assert.deepEqual(JSON.parse(output.at(-1)), [value, 'dev:dev']);
  assert.equal(existsSync(marker), true);
  await h.stop();
});

test('Stopping or cancelling task inputs ignores late replies and retry starts with fresh answers', async t => {
  const p = project(t);
  configure(p.root, [echo('run', '${input:text}', '${input:target}')], [text, target]);
  const h = await launch(t, p);
  await choose(h);
  h.result(await h.next('pick'), 'old');
  const pending = await h.next('pick');
  h.send({ type: 'task', op: 'stop' });
  assert.equal((await h.next('dismissPick')).requestId, pending.requestId);
  assert.equal((await h.next('task')).event.cancelled, true);
  h.result(pending, 1);
  await choose(h);
  h.result(await h.next('pick'), undefined, false);
  await choose(h);
  h.result(await h.next('pick'), 'discarded');
  h.result(await h.next('pick'), 99);
  await choose(h);
  h.result(await h.next('pick'), '');
  h.result(await h.next('pick'), 1);
  const review = await h.next('taskConfirm');
  assert.deepEqual(review.command.slice(-2), ['', 'prod']);
  h.result(review, true);
  assert.deepEqual(JSON.parse(await finish(h)), ['', 'prod']);
  await h.stop();
});

test('Task input definitions belong to their folder or workspace file, including resolved provider tasks', async t => {
  const p = project(t);
  const folders = [{ name: 'App', path: p.root }, { name: 'Library', path: join(p.dir, 'lib') }];
  const file = join(p.dir, 'Test.code-workspace');
  const tasks = [{ label: 'Greet', type: 'gpui-greeting', text: '${input:text}' }];
  for (const { name, path } of folders) configure(path, tasks, [{ ...text, default: name }]);
  writeFileSync(file, JSON.stringify({ folders, tasks: { tasks, inputs: [{ ...text, default: 'shared' }] } }));
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(folders), CODE_GPUI_WORKSPACE_FILE: file };
  const h = await launch(t, p, resolve('../examples/tasks-extension'));
  for (const [index, value] of ['App', 'Library', 'shared'].entries()) {
    await choose(h, row => row.description === (value === 'shared' ? 'Test.code-workspace' : value));
    const input = await h.next('pick');
    // Folders share the last answer to a question with the same name.
    assert.equal(input.initialValue, ['App', 'App', 'Library'][index]);
    h.result(input, value);
    const review = await h.next('taskConfirm');
    assert.equal(review.command.at(-1), value);
    h.result(review, true);
    assert.equal(await finish(h), value);
  }
  await h.stop();
});

test('Malformed and unknown inputs fail before any prompt or review, and the last one of several counts', async t => {
  const p = project(t);
  const bad = ['execute', 'missing', 'empty', 'odd'];
  configure(p.root, [...bad.map(id => echo(id, '${input:text}', '${input:' + id + '}')), echo('ok', 'ok'), echo('twice', '${input:twice}')], [
    text, { id: 'execute', type: 'command', command: '' }, { id: 'empty', type: 'pickString' }, { id: 'odd', type: 'number' },
    { ...text, id: 'twice', default: 'first' }, { ...text, id: 'twice', default: 'second' },
  ]);
  const h = await launch(t, p);
  for (const [i, expected] of [/requires a command ID/, /Undefined input variable 'missing' encountered/, /must include 'options'/, /can only be of type/].entries()) {
    await choose(h, bad[i]);
    assert.match((await h.next('error')).text, expected);
  }
  await choose(h, 'ok');
  const review = await h.next('taskConfirm');
  assert.equal(review.name, 'ok');
  h.result(review, false);
  await choose(h, 'twice');
  const twice = await h.next('pick');
  assert.equal(twice.initialValue, 'second');
  h.result(twice, undefined, false);
  await h.stop(/Error: (?:Command task input|Undefined input variable|Input variable)[^\n]*/g);
});

test('Passwords are typed out of sight, and only the program sees them', async t => {
  const p = project(t);
  const secret = { id: 'secret', type: 'promptString', description: 'Token', password: true };
  configure(p.root, [{ ...echo('login', '--token=${input:secret}', '${input:text}'), options: { env: { TOKEN: '${input:secret}' } } }], [secret, text]);
  const h = await launch(t, p);
  for (const initial of ['hello', 'user']) {
    await choose(h);
    const prompt = await h.next('pick');
    assert.equal(prompt.options.password, true);
    assert.equal(prompt.initialValue, undefined);
    h.result(prompt, 'pa ss');
    // Another answer is there again the next time.
    const open = await h.next('pick');
    assert.equal(open.options.password, undefined);
    assert.equal(open.initialValue, initial);
    h.result(open, 'user');
    const review = await h.next('taskConfirm');
    assert.deepEqual(review.command.slice(-2), ['--token=${input:secret}', 'user']);
    assert.doesNotMatch(JSON.stringify(review), /pa ss/);
    h.result(review, true);
    assert.deepEqual(JSON.parse(await finish(h)), ['--token=pa ss', 'user']);
  }
  await h.stop();
});

test('Shell task arguments keep input text literal in the review and executed command', async t => {
  const p = project(t);
  const value = "a 'quoted' option $(echo surprise) & two";
  const { args, ...task } = echo('Shell', '${input:text}');
  const shell = { ...task, type: 'shell', args: args.map(value => ({ value, quoting: 'strong' })) };
  if (process.platform !== 'win32') shell.options = { shell: { executable: '/bin/sh' } };
  configure(p.root, [shell], [text]);
  const h = await launch(t, p);
  await choose(h);
  h.result(await h.next('pick'), value);
  const review = await h.next('taskConfirm');
  assert.match(review.command.at(-1), /echo surprise/);
  assert.doesNotMatch(review.command.at(-1), /input:text/);
  h.result(review, true);
  assert.deepEqual(JSON.parse(await finish(h)), [value]);
  await h.stop();
});

test('Stop Debugging cancels preLaunchTask input and a retry must review the resolved command', async t => {
  const p = project(t);
  configure(p.root, [echo('Build', '${input:text}')], [text]);
  writeFileSync(join(p.root, '.vscode/launch.json'), JSON.stringify({ configurations: [
    { name: 'Launch', type: 'inline', request: 'launch', program: 'test.js', preLaunchTask: 'Build' },
  ] }));
  const h = await launch(t, p, resolve('test/inline-debug'));
  async function start() {
    h.command('inline.startTaskLaunch');
    h.result(await h.next('pick'), 0);
    return h.next('pick');
  }
  const input = await start();
  h.send({ type: 'debug', action: 'stop' });
  assert.equal((await h.next('dismissPick')).requestId, input.requestId);
  h.result(input, 'late');
  assert.deepEqual(await h.message(), { started: false, active: false });
  h.result(await start(), 'new');
  const retry = await h.next('taskConfirm');
  assert.equal(retry.command.at(-1), 'new');
  h.result(retry, false);
  assert.deepEqual(await h.message(), { started: false, active: false });
  await h.stop();
});

const inputExtension = resolve('test/input-fixture');
const command = args => ({ type: 'command', id: 'value', command: 'input.value', args });

test('Input commands require fresh approval, use one exact argument and never approve the task', async t => {
  const p = project(t);
  const args = { value: '${command:input.value} ${input:value} & more', options: ['a', 1] };
  configure(p.root, [
    { ...echo('first', '${input:value}'), hide: true },
    { ...echo('second', '${input:value}', '${command:input.value}'), dependsOn: 'first' },
  ], [command(args)]);
  const h = await launch(t, p, inputExtension);
  const calls = async () => { h.command('input.calls'); return h.message(); };
  await choose(h);
  const declined = await h.next('taskConfirm');
  assert.equal(declined.inputCommand, true);
  assert.equal(declined.name, 'first');
  assert.equal(declined.cwd, p.root);
  assert.deepEqual(declined.command, ['input.value', JSON.stringify(args)]);
  assert.deepEqual(await calls(), []);
  h.result(declined, false);
  await choose(h);
  const accepted = await h.next('taskConfirm');
  assert.deepEqual(accepted.command, declined.command);
  assert.deepEqual(await calls(), []);
  h.result(accepted, true);
  const direct = await h.next('taskConfirm');
  assert.equal(direct.inputCommand, true);
  const variables = ['${input:value}', '${command:input.value}'];
  assert.deepEqual(JSON.parse(direct.command[1]), variables);
  h.result(direct, true);
  const first = await h.next('taskConfirm');
  assert.equal(first.inputCommand, undefined);
  assert.equal(first.command.at(-1), args.value);
  h.result(first, true);
  const second = await h.next('taskConfirm');
  assert.deepEqual(second.command.slice(-2), [args.value, 'task']);
  assert.deepEqual(await calls(), [args, variables]);
  h.result(second, true);
  const lines = (await finish(h)).split('\n');
  assert.deepEqual(lines.filter(line => line.startsWith('[')).map(line => JSON.parse(line)), [[args.value], [args.value, 'task']]);
  await h.stop();
});

test('Cancellation during a pending command releases the task slot and ignores a late string', async t => {
  const p = project(t);
  configure(p.root, [echo('Slow', '${input:value}'), echo('Next', 'next')], [command({ defer: true })]);
  const h = await launch(t, p, inputExtension);
  await choose(h, 'Slow');
  const pending = await h.next('taskConfirm');
  const reviewId = pending.requestId;
  h.result(pending, true);
  assert.equal(await h.message(), 'waiting');
  h.send({ type: 'cancelInput', id: reviewId });
  assert.deepEqual((await h.next('task')).event, { op: 'inputDone', id: reviewId, ok: false });
  await choose(h, 'Next');
  h.command('input.resume');
  const review = await h.next('taskConfirm');
  assert.equal(review.name, 'Next');
  h.result(review, true);
  assert.deepEqual(JSON.parse(await finish(h)), ['next']);
  await h.stop();
});

test('A cancelled or non-string command result never starts a task', async t => {
  const p = project(t);
  configure(p.root, [echo('None', '${input:none}'), echo('Bad', '${input:value}'), echo('Next', 'ok')],
    [{ ...command({}), id: 'none' }, command({ value: 42 })]);
  const h = await launch(t, p, inputExtension);
  await choose(h, 'None');
  h.result(await h.next('taskConfirm'), true);
  assert.equal((await h.next('task')).event.ok, false);
  h.command('input.calls');
  assert.deepEqual(await h.message(), [{}]);
  await choose(h, 'Bad');
  const bad = await h.next('taskConfirm');
  assert.equal(bad.inputCommand, true);
  h.result(bad, true);
  assert.match((await h.next('error')).text, /must return a string/);
  await choose(h, 'Next');
  const next = await h.next('taskConfirm');
  assert.equal(next.name, 'Next');
  h.result(next, false);
  await h.stop(/Error: Input command must return a string: input.value/);
});

test('Debug inputs come from the selected folder, cancel cleanly, and resolve before the substituted callback', async t => {
  const p = project(t);
  const folders = [{ name: 'App', path: p.root }, { name: 'Library', path: join(p.dir, 'lib') }];
  const file = join(p.dir, 'Test.code-workspace');
  for (const { name, path } of folders) {
    mkdirSync(join(path, '.vscode'), { recursive: true });
    writeFileSync(join(path, '.vscode/launch.json'), JSON.stringify({
      configurations: [{
        name: 'Launch', type: 'inline', request: 'launch', program: '${input:target}.js',
        args: ['${input:text}', { inner: '${input:value}', choice: '${input:target}' }, '${command:inlineTarget}'],
      }],
      inputs: [target, { ...text, default: name }, command({ value: name })],
    }));
  }
  writeFileSync(file, JSON.stringify({ folders }));
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(folders), CODE_GPUI_WORKSPACE_FILE: file };
  const h = await launch(t, p, resolve('test/inline-debug'), inputExtension);
  async function start(last = 'Library') {
    h.command('inline.startTaskLaunch');
    h.result(await h.next('pick'), 0);
    const pick = await h.next('pick');
    assert.match(pick.title, /Debug input · Target/);
    assert.equal(pick.items[0].label, 'Development: dev');
    h.result(pick, 0);
    const prompt = await h.next('pick');
    assert.equal(prompt.initialValue, last);
    h.result(prompt, '${input:target}');
    return h.next('taskConfirm');
  }
  const stale = await start();
  h.send({ type: 'debug', action: 'stop' });
  assert.deepEqual((await h.next('task')).event, { op: 'dismissReview', id: stale.requestId });
  h.result(stale, true);
  assert.deepEqual(await h.message(), { started: false, active: false });
  const review = await start('${input:target}');
  assert.deepEqual(review.command, ['input.value', JSON.stringify({ value: 'Library' })]);
  assert.equal(review.cwd, folders[1].path);
  h.result(review, true);
  const direct = await h.next('taskConfirm');
  assert.equal(direct.command[0], 'input.value');
  assert.equal(JSON.parse(direct.command[1]).program, '${input:target}.js');
  h.result(direct, true);
  assert.deepEqual(await h.message(), { started: true, active: true });
  h.command('inline.scope');
  const scope = await h.message();
  assert.equal(scope.unresolved, true);
  assert.equal(scope.after, 'dev.js');
  assert.deepEqual(scope.args, ['${input:target}', { inner: 'Library', choice: 'dev' }, 'debug']);
  h.command('input.calls');
  assert.equal((await h.message()).length, 2);
  h.send({ type: 'debug', action: 'stop' });
  await h.stop();
});

test('An extension-supplied debug configuration can read folder inputs or cancel a picker', async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/launch.json'), JSON.stringify({ configurations: [], inputs: [target] }));
  const h = await launch(t, p, resolve('test/inline-debug'), inputExtension);
  async function start() {
    h.send({ type: 'command', id: 'input.start', args: [{
      name: 'From extension', type: 'inline', request: 'launch', program: '${input:target}',
    }] });
    h.result(await h.next('pick'), 0);
    return h.next('pick');
  }
  h.result(await start(), undefined, false);
  assert.deepEqual(await h.message(), { started: false });
  h.result(await start(), 1);
  assert.deepEqual(await h.message(), { started: true });
  h.command('inline.scope');
  assert.equal((await h.message()).program, 'prod');
  h.send({ type: 'debug', action: 'stop' });
  await h.stop();
});

test('Workspace-level debug inputs resolve in the unscoped launch configuration', async t => {
  const p = project(t);
  const folders = [{ name: 'App', path: p.root }];
  const file = join(p.dir, 'Test.code-workspace');
  const config = { name: 'Shared', type: 'inline', request: 'launch', program: '${input:text}' };
  writeFileSync(file, JSON.stringify({ folders, launch: {
    configurations: [config], inputs: [{ ...text, default: 'workspace' }],
  } }));
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(folders), CODE_GPUI_WORKSPACE_FILE: file };
  const h = await launch(t, p, resolve('test/inline-debug'));
  h.send({ type: 'debug', action: 'start', file: p.path });
  h.result(await h.next('pick'), 0);
  const prompt = await h.next('pick');
  assert.equal(prompt.initialValue, 'workspace');
  h.result(prompt, 'selected');
  for (;;) {
    const { update } = await h.next('debug');
    if (update.kind === 'output' && update.text === 'selected') break;
  }
  h.command('inline.scope');
  const scope = await h.message();
  assert.equal(scope.folder, null);
  assert.equal(scope.program, 'selected');
  h.send({ type: 'debug', action: 'stop' });
  await h.stop();
});
