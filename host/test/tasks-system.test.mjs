import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';
import test from 'node:test';
import { displayPath, launch, project } from './helpers.mjs';

function setup(t, desktop = false) {
  const p = project(t);
  p.preload = './test/proxy-probe.mjs';
  p.env = { CODE_GPUI_TEST_PROXY: 'MainThreadTask', CODE_GPUI_TASK_TERMINALS: desktop ? '1' : '0' };
  const commands = ['watch', 'complete', 'system', 'disable', 'tasks', 'shell', 'listen', 'dispose'];
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'task-system', publisher: 'test', version: '1.0.0', engines: { vscode: '^1.95.0' },
    main: './index.cjs', enabledApiProposals: ['taskProblemMatcherStatus'], contributes: {
      commands: commands.map(name => ({ command: 'probe.' + name, title: name,
        enablement: name === 'shell' ? 'shellExecutionSupported' : undefined })),
      taskDefinitions: [{ type: 'probe', when: 'customExecutionSupported && processExecutionSupported' },
        { type: 'hidden', when: '!processExecutionSupported' }],
    },
  }));
  const activate = function () {
    const v = require('vscode');
    const api = globalThis.testProxy;
    const command = (name, action) => v.commands.registerCommand('probe.' + name, async (...args) => {
      let result;
      try { result = await action(...args); }
      catch (error) { result = error.message; }
      v.window.showInformationMessage(JSON.stringify(result ?? 'ok'));
    });
    function task(name, type = 'probe') {
      return new v.Task({ type, name }, v.TaskScope.Workspace, name, 'Probe', new v.CustomExecution(async () => {
        const write = new v.EventEmitter();
        const exit = new v.EventEmitter();
        return {
          onDidWrite: write.event, onDidClose: exit.event,
          open() { write.fire('ready ' + name); },
          close() { exit.fire(99); },
        };
      }));
    }
    const providers = ['probe', 'hidden'].map(type =>
      v.tasks.registerTaskProvider(type, { provideTasks: () => [task(type, type)] }));
    command('dispose', () => providers.forEach(provider => provider.dispose()));
    command('listen', () => {
      const events = new Map();
      v.tasks.onDidStartTask(({ execution }) => events.set(execution, []));
      v.tasks.onDidStartTaskProblemMatchers(({ execution }) => events.get(execution).push('start'));
      v.tasks.onDidEndTaskProblemMatchers(({ execution, hasErrors }) => events.get(execution).push(['end', hasErrors]));
      v.tasks.onDidEndTask(({ execution }) => {
        v.window.showInformationMessage(JSON.stringify(events.get(execution)));
        events.delete(execution);
      });
    });
    command('tasks', async () => (await v.tasks.fetchTasks()).map(task => task.name));
    command('watch', async name => { await v.tasks.executeTask(task(name)); });
    command('complete', (id, code) => api.$customExecutionComplete(id, code));
    command('system', async platform => {
      await api.$registerTaskSystem('file', { scheme: 'file', platform, authority: '' });
      await api.$registerTaskSystem('vscode-remote', { scheme: 'vscode-remote', platform: 'Web', authority: '' });
    });
    command('disable', () => api.$registerSupportedExecutions(undefined, false));
  };
  writeFileSync(join(p.dir, 'index.cjs'), 'exports.activate = ' + activate.toString());
  mkdirSync(join(p.root, '.vscode'));
  return p;
}

function invoke(h, name, ...args) {
  h.send({ type: 'command', id: 'probe.' + name, args });
  return h.message();
}

test('task system platform, partial execution registration and provider when clauses gate the native task list', async t => {
  const p = setup(t), task = label => ({ tasks: [{ label, type: 'shell', command: 'unused' }] });
  writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({
    linux: task('Linux'), osx: task('Mac'), windows: task('Windows'),
  }));
  const h = await launch(t, p, p.dir);
  assert.equal((await h.next('menus')).palette['probe.shell'], 0xffffffff);
  const alternate = process.platform === 'darwin' ? ['linux', 'Linux'] : ['darwin', 'Mac'];
  assert.equal(await invoke(h, 'system', alternate[0]), 'ok');
  async function names() {
    h.command('probe.tasks');
    assert.match((await h.told()).text, /doesn't support global OS specific tasks/);
    return h.message();
  }
  assert.deepEqual(await names(), [alternate[1], 'probe']);
  assert.equal(await invoke(h, 'disable'), 'ok');
  assert.equal((await h.next('menus')).palette['probe.shell'], 0);
  assert.deepEqual(await names(), ['probe']);
  assert.equal(await invoke(h, 'dispose'), 'ok');
  assert.deepEqual(await names(), []);
  await h.stop();
});

test('review resolves task variables through the active editor and folder, then uses the task PATH', async t => {
  const p = setup(t);
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify({ 'fixture.greeting': 'hello' }));
  writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({
    tasks: [{ type: 'process', label: 'review', command: basename(process.execPath),
      args: ['${config:fixture.greeting}', '${lineNumber}:${columnNumber}', '${selectedText}', '${cwd}', '${input:literal}'],
      options: { env: { PATH: dirname(process.execPath) } } }],
    inputs: [{ id: 'literal', type: 'promptString' }],
  }));
  const h = await launch(t, p, p.dir);
  h.send({ type: 'document', path: p.path, version: 1, languageId: 'javascript',
    text: 'one\nfoo 🌕', dirty: false, active: true,
    anchor: { line: 1, character: 4 }, activePosition: { line: 1, character: 6 } });
  h.command('workbench.action.tasks.runTask');
  h.result(await h.next('pick'), 0);
  const prompt = await h.next('pick');
  h.send({ type: 'blur' });
  h.result(prompt, '${selectedText}');
  const review = await h.next('taskConfirm');
  assert.deepEqual(review.command, [process.execPath, 'hello', '2:7', '🌕', displayPath(p.root), '${selectedText}']);
  h.result(review, false);
  await h.stop();
});

for (const desktop of [false, true]) {
  test('task completion RPC settles only the requested custom execution in ' + (desktop ? 'desktop' : 'headless') + ' terminals', async t => {
    const p = setup(t, desktop);
    const h = await launch(t, p, p.dir);
    async function start(name) {
      h.send({ type: 'command', id: 'probe.watch', args: [name] });
      const review = await h.next('taskConfirm');
      h.result(review, true);
      assert.equal(await h.message(), 'ok');
      const { run, op } = (await h.next('task')).event;
      assert.equal(op, 'started');
      assert.equal((await h.next('task')).event.text, 'ready ' + name);
      return run;
    }
    const a = await start('first');
    const b = await start('second');
    assert.match(await invoke(h, 'complete', b, 2.5), /Invalid custom task exit code/);
    assert.equal(await invoke(h, 'complete', b, 7), 'ok');
    const second = (await h.next('task')).event;
    assert.deepEqual([second.op, second.run, second.code, second.cancelled], ['ended', b, 7, false]);
    assert.match(await invoke(h, 'complete', b, 9), /not found/);
    assert.equal(await invoke(h, 'complete', a), 'ok');
    const first = (await h.next('task')).event;
    assert.deepEqual([first.op, first.run, first.code, first.cancelled], ['ended', a, undefined, false]);
    if (desktop) {
      const titles = [];
      while (titles.length < 2) {
        const { event } = await h.next('terminal');
        if (event.op === 'title') titles.push(event.name);
      }
      assert.deepEqual(titles, ['second · Exited with code 7', 'first · Completed']);
    }
    await h.stop();
  });
}

test('matcher status events use the original task execution and report errors separately for each watch cycle', async t => {
  const p = setup(t);
  const task = (label, problemMatcher, text, isBackground = false) => ({
    type: 'process', label, problemMatcher, isBackground, command: process.execPath,
    args: ['-e', 'process.stdout.write(' + JSON.stringify(text) + ')'],
  });
  writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({
    tasks: [
      task('Compile', '$gcc', 'source.c:4:6: error: broken'),
      task('Watch', '$tsc-watch', [
        'index.ts(1,1): error TS123: First error',
        'Found 1 error. Watching for file changes.',
        'File change detected. Starting incremental compilation...',
        'Found 0 errors. Watching for file changes.',
      ].join('\n'), true),
      task('Plain', [], 'source.c:4:6: error: ignored'),
    ],
  }));
  const h = await launch(t, p, p.dir);
  assert.equal(await invoke(h, 'listen'), 'ok');
  for (const [handle, expected] of [
    ['start', ['end', true]],
    ['start', ['end', true], 'start', ['end', false]],
    [],
  ].entries()) {
    h.send({ type: 'task', op: 'pick' });
    h.result(await h.next('pick'), handle);
    h.result(await h.next('taskConfirm'), true);
    assert.deepEqual(await h.message(), expected);
  }
  await h.stop();
});

test('a custom completion cannot bypass task approval or finish a native process', async t => {
  const p = setup(t, true);
  writeFileSync(join(p.root, 'missing-command'), 'unused');
  writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({
    tasks: [{ type: 'process', label: 'Native', command: 'missing-command',
      options: { env: { PATH: dirname(process.execPath) } } }],
  }));
  const h = await launch(t, p, p.dir);
  h.send({ type: 'task', op: 'pick' });
  h.result(await h.next('pick'), 0);
  const review = await h.next('taskConfirm');
  // A same-name workspace file outside PATH must not become the executable.
  assert.deepEqual(review.command, ['missing-command']);
  assert.match(await invoke(h, 'complete', review.run, 0), /not found/);
  h.result(review, true);
  assert.equal((await h.next('task')).event.op, 'started');
  const { event: open } = await h.next('terminal');
  assert.equal(open.op, 'open');
  assert.match(await invoke(h, 'complete', review.run, 0), /not found/);
  h.send({ type: 'terminal', op: 'exit', id: open.id, code: 4 });
  assert.equal((await h.next('task')).event.code, 4);
  await h.stop();
});

test('withdrawing shell support invalidates a pending task review', async t => {
  const p = setup(t, true);
  writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({
    tasks: [{ type: 'shell', label: 'Shell', command: 'echo Hello' }],
  }));
  const h = await launch(t, p, p.dir);
  h.send({ type: 'task', op: 'pick' });
  h.result(await h.next('pick'), 0);
  const review = await h.next('taskConfirm');
  assert.equal(await invoke(h, 'disable'), 'ok');
  h.result(review, true);
  assert.equal((await h.next('error')).text, 'Task execution is unavailable for Shell');
  assert.ok(!h.pendingTypes().includes('terminal'));
  await h.stop(/Error: Task execution is unavailable for Shell/);
});
