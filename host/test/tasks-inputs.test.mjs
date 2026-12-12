import assert from 'node:assert/strict';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

function configure(folder, tasks, inputs) {
  mkdirSync(join(folder, '.vscode'), { recursive: true });
  writeFileSync(join(folder, '.vscode/tasks.json'), JSON.stringify({ tasks, inputs }));
}

async function choose(h, handle = 0) {
  h.send({ type: 'task', op: 'pick' });
  const picker = await h.next('pick');
  assert.equal(picker.title, 'Run Task');
  h.result(picker, handle);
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
    { handle: 0, label: 'Development', description: 'dev (default)' }, { handle: 1, label: 'prod' },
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
    await choose(h, index);
    const input = await h.next('pick');
    assert.equal(input.initialValue, value);
    h.result(input, value);
    const review = await h.next('taskConfirm');
    assert.equal(review.command.at(-1), value);
    h.result(review, true);
    assert.equal(await finish(h), value);
  }
  await h.stop();
});

test('Password, command, unknown and duplicate inputs fail before any prompt or review', async t => {
  const p = project(t);
  const bad = ['secret', 'execute', 'missing', 'duplicate'];
  configure(p.root, [...bad.map(id => echo(id, '${input:text}', '${input:' + id + '}')), echo('ok', 'ok')], [
    text, { ...text, id: 'secret', password: true }, { id: 'execute', type: 'command', command: 'run' },
    { ...text, id: 'duplicate' }, { ...text, id: 'duplicate' },
  ]);
  const h = await launch(t, p);
  for (const [i, expected] of [/Password/, /Command/, /Unknown/, /Ambiguous/].entries()) {
    await choose(h, i);
    assert.match((await h.next('error')).text, expected);
  }
  await choose(h, bad.length);
  const review = await h.next('taskConfirm');
  assert.equal(review.name, 'ok');
  h.result(review, false);
  await h.stop(/Error: (?:Password|Command|Unknown|Ambiguous) task input[^\n]*/g);
});

test('Shell task arguments keep input text literal in the review and executed command', async t => {
  const p = project(t);
  const value = "a 'quoted' option $(echo surprise) & two";
  const shell = { ...echo('Shell', { value: '${input:text}', quoting: 'strong' }), type: 'shell' };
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
