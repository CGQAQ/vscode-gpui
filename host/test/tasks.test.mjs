import assert from 'node:assert/strict';
import { test } from 'node:test';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const greeting = resolve('../examples/tasks-extension');

function configure(p, tasks) {
  mkdirSync(join(p.root, '.vscode'));
  const config = '{\n// JSONC\n"version": "2.0.0", "tasks": ' + JSON.stringify(tasks) + ',\n}';
  writeFileSync(join(p.root, '.vscode', 'tasks.json'), config);
}

async function review(h, name, group) {
  h.send({ type: 'task', op: 'pick', group });
  const pick = await h.next('pick');
  const item = pick.items.find(item => item.label === name);
  assert.ok(item, JSON.stringify(pick));
  h.result(pick, item.handle);
  return h.next('taskConfirm');
}

async function result(h, confirm) {
  h.result(confirm, true);
  const started = (await h.next('task')).event;
  assert.equal(started.op, 'started');
  assert.equal(started.name, confirm.name);
  let output = '';
  for (;;) {
    const { event } = await h.next('task');
    if (event.op === 'ended') return { ...event, output };
    assert.equal(event.op, 'output');
    output += event.text;
  }
}

test('JSONC workspace tasks stay inert until explicit review, with variables, environment and literal arguments', async t => {
  const p = project(t);
  const marker = join(p.root, 'marker');
  const windows = process.platform === 'win32';
  const text = windows ? "a 'quoted' value $(New-Item unexpected) & echo other" : "a 'quoted' value $(touch unexpected)";
  const shellArgs = [text, 'a "double quote"', 'a path ending in \\'];
  configure(p, [
    {
      type: 'process', label: 'Process', group: { kind: 'build', isDefault: true },
      runOptions: { runOn: 'folderOpen' }, command: process.execPath,
      args: ['-e', "require('node:fs').writeFileSync('marker','ok'); console.log(process.env.GREETING, process.argv[1]); console.error('finished'); process.exitCode=7", '${workspaceFolderBasename}'],
      options: { cwd: '${workspaceFolder}', env: { GREETING: 'hello' } },
    },
    windows ? {
      type: 'shell', label: 'Shell', command: process.execPath,
      args: ['-e', 'console.log(JSON.stringify(process.argv.slice(1)))', '--', ...shellArgs].map(value => ({ value, quoting: 'strong' })),
    } : {
      type: 'shell', label: 'Shell', command: '/usr/bin/printf', args: ['%s\\n', text],
      options: { shell: { executable: '/bin/sh', args: ['-c'] } },
    },
  ]);
  const h = await launch(t, p);
  h.send({ type: 'task', op: 'pick', group: 'build' });
  const cancelled = await h.next('taskConfirm');
  assert.equal(cancelled.name, 'Process');
  assert.equal(cancelled.cwd, p.root);
  assert.deepEqual(cancelled.environment, ['GREETING']);
  assert.equal(cancelled.command.at(-1), 'project');
  assert.ok(!existsSync(marker));
  h.result(cancelled, false, false);
  const approved = await review(h, 'Process');
  assert.ok(!existsSync(marker));
  const run = await result(h, approved);
  assert.equal(run.code, 7);
  assert.equal(run.cancelled, false);
  assert.match(run.output, /hello project/);
  assert.match(run.output, /finished/);
  assert.ok(existsSync(marker));
  const shell = await result(h, await review(h, 'Shell'));
  assert.equal(shell.code, 0);
  if (windows) assert.deepEqual(JSON.parse(shell.output), shellArgs);
  else assert.equal(shell.output, text + '\n');
  assert.ok(!existsSync(join(p.root, 'unexpected')));
  await h.stop();
});

test('Task provider activation, resolveTask, fetchTasks, and approved extension executeTask', async t => {
  const p = project(t);
  configure(p, [{ label: 'Custom', type: 'gpui-greeting', text: 'Configured greeting' }]);
  const h = await launch(t, p, greeting);
  h.send({ type: 'task', op: 'detect', token: 7, folder: 0 });
  assert.deepEqual((await h.next('task')).event, { op: 'detected', token: 7, items: [
    { label: 'Say hello', definition: { type: 'gpui-greeting', text: 'Hello from a VS Code task!' } },
  ] });
  const custom = await result(h, await review(h, 'Custom'));
  assert.equal(custom.output, 'Configured greeting\n');
  h.command('gpui.runGreeting');
  const request = await h.next('taskConfirm');
  assert.equal(request.name, 'Say hello');
  assert.equal(request.source, 'code-gpui.greeting-task');
  const provided = await result(h, request);
  assert.equal(provided.code, 0);
  assert.equal(provided.output, 'Hello from a VS Code task!\n');
  await h.stop();
});

function lifecycleFixture(p) {
  const dir = join(p.dir, 'lifecycle');
  mkdirSync(dir);
  writeFileSync(join(dir, 'package.json'), JSON.stringify({
    publisher: 'gpui', name: 'lifecycle', version: '0.1.0', engines: { vscode: '^1.80.0' },
    main: './extension.js', contributes: { commands: ['run', 'cancel'].map(name =>
      ({ command: 'lifecycle.' + name, title: name })) },
  }));
  const source = function () {
    const v = require('vscode');
    const report = data => v.window.showInformationMessage(JSON.stringify(data));
    let current;
    const events = [];
    v.tasks.onDidStartTask(e => events.push(['start', e.execution === current, v.tasks.taskExecutions.length]));
    v.tasks.onDidStartTaskProcess(e => events.push(['pid', e.processId > 0]));
    v.tasks.onDidEndTaskProcess(e => events.push(['exit', e.exitCode]));
    v.tasks.onDidEndTask(e => {
      events.push(['end', e.execution === current, v.tasks.taskExecutions.length]);
      report(events);
    });
    v.commands.registerCommand('lifecycle.run', async () => {
      const processTask = new v.ProcessExecution(process.execPath, ['-e',
        "console.log('ready'); setInterval(() => {}, 10000)"]);
      try {
        current = await v.tasks.executeTask(new v.Task({ type: 'process' }, v.TaskScope.Workspace,
          'Watch', 'lifecycle', processTask));
      } catch (error) { report({ rejected: error.message }); }
    });
    v.commands.registerCommand('lifecycle.cancel', () => current.terminate());
  };
  writeFileSync(join(dir, 'extension.js'), 'exports.activate = ' + source.toString());
  return dir;
}

test('desktop task process events use the native PID and exit status for the approved execution', async t => {
  const p = project(t);
  p.env = { CODE_GPUI_TASK_TERMINALS: '1' };
  const h = await launch(t, p, lifecycleFixture(p));
  h.command('lifecycle.run');
  h.result(await h.next('taskConfirm'), true);
  const { event } = await h.next('terminal');
  assert.equal(event.op, 'open');
  assert.equal(event.task, true);
  const id = event.id;
  h.send({ type: 'terminal', op: 'pid', id, pid: 321 });
  h.send({ type: 'terminal', op: 'exit', id, code: 7 });
  assert.deepEqual(await h.message(), [
    ['start', true, 1], ['pid', true], ['exit', 7], ['end', true, 0],
  ]);
  await h.stop();
});

for (const via of ['extension', 'workbench']) {
  test('Task and process lifecycle events with termination from the ' + via, async t => {
    const p = project(t);
    const h = await launch(t, p, lifecycleFixture(p));
    h.command('lifecycle.run');
    h.result(await h.next('taskConfirm'), false, false);
    assert.match((await h.message()).rejected, /cancelled/);
    h.command('lifecycle.run');
    h.result(await h.next('taskConfirm'), true);
    assert.equal((await h.next('task')).event.op, 'started');
    assert.match((await h.next('task')).event.text, /ready/);
    if (via === 'extension') h.command('lifecycle.cancel');
    else h.send({ type: 'task', op: 'stop' });
    const ended = (await h.next('task')).event;
    assert.equal(ended.op, 'ended');
    assert.equal(ended.cancelled, true);
    // Windows reports TerminateProcess's status. Unix reports the signal separately.
    assert.equal(ended.code, process.platform === 'win32' ? 1 : undefined);
    assert.deepEqual(await h.message(), [
      ['start', true, 1], ['pid', true], ['exit', ended.code ?? null], ['end', true, 0],
    ]);
    await h.stop();
  });
}

test('Stop terminates a Windows task and its running child process', { skip: process.platform !== 'win32' }, async t => {
  const p = project(t);
  // Use a private pipe to relay readiness. An orphan would otherwise inherit
  // the task output pipe and delay the end event until it exits on its own.
  const fixture = [
    "const { spawn } = require('node:child_process');",
    "const child = spawn(process.execPath, ['-e',",
    "  'console.log(JSON.stringify([process.ppid, process.pid])); setTimeout(() => {}, 15000)'",
    "], { windowsHide: true });",
    "child.stdout.pipe(process.stdout);",
  ].join('\n');
  configure(p, [{ label: 'Tree', type: 'process', command: process.execPath, args: ['-e', fixture] }]);
  const h = await launch(t, p);
  h.result(await review(h, 'Tree'), true);
  assert.equal((await h.next('task')).event.op, 'started');
  const [parent, child] = JSON.parse((await h.next('task')).event.text);
  assert.notEqual(parent, child);
  for (const pid of [parent, child]) assert.ok(process.kill(pid, 0));
  h.send({ type: 'task', op: 'stop' });
  const ended = (await h.next('task')).event;
  assert.equal(ended.op, 'ended');
  assert.equal(ended.cancelled, true);
  for (const pid of [parent, child]) assert.throws(() => process.kill(pid, 0), { code: 'ESRCH' });
  await h.stop();
});

test('Unknown variables stay for the shell, and those without a value say why', async t => {
  const p = project(t);
  configure(p, [{ label: 'Unknown', type: 'shell', command: 'echo ${HOME} ${other:thing}' },
    { label: 'File', type: 'shell', command: 'echo ${fileBasename}' }]);
  const h = await launch(t, p);
  h.send({ type: 'task', op: 'pick' });
  h.result(await h.next('pick'), 0);
  const review = await h.next('taskConfirm');
  assert.equal(review.command.at(-1), 'echo ${HOME} ${other:thing}');
  h.result(review, false);
  h.send({ type: 'task', op: 'pick' });
  h.result(await h.next('pick'), 1);
  assert.match((await h.next('error')).text, /Variable \$\{fileBasename\} can not be resolved. Please open an editor./);
  await h.stop(/Error: Variable [^\n]*/);
});

test('A failed spawn releases the task slot and closing the workbench terminates a running task', async t => {
  const p = project(t);
  configure(p, [
    { label: 'Missing', type: 'process', command: join(p.root, 'missing') },
    { label: 'Watch', type: 'process', command: process.execPath,
      args: ['-e', 'console.log(process.pid); setInterval(() => {}, 10000)'] },
  ]);
  const h = await launch(t, p);
  const failed = await result(h, await review(h, 'Missing'));
  assert.match(failed.error, /ENOENT/);
  assert.equal(failed.cancelled, false);
  h.result(await review(h, 'Watch'), true);
  assert.equal((await h.next('task')).event.op, 'started');
  const pid = Number((await h.next('task')).event.text.trim());
  assert.ok(Number.isInteger(pid) && pid > 0);
  await h.stop();
  assert.throws(() => process.kill(pid, 0), { code: 'ESRCH' });
});
