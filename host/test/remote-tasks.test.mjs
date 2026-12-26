// Tasks of a window with a folder of another computer. Nothing of them may
// mean this one: no path, no variable, no shell and no program.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { buildServer } from '../build-server.mjs';
import { displayPath, fsPath, launch, project } from './helpers.mjs';

const server = await buildServer();
const fixture = join(import.meta.dirname, 'remote-fixture');
const address = path => `vscode-remote://test%2Bbox${pathToFileURL(path).pathname.replace(/^\/([A-Z]):/i, (_, drive) => `/${drive.toLowerCase()}%3A`)}`;

const code = `const { tasks, workspace, window, commands, Task, TaskScope, ShellExecution, CustomExecution, EventEmitter } = require('vscode');
exports.activate = context => {
  const name = context.extension.id.slice(5), say = value => window.showInformationMessage(JSON.stringify(value));
  const make = (label, execution, matcher) => new Task({ type: name, label }, TaskScope.Workspace, label, name, execution, matcher);
  const custom = new CustomExecution(async definition => {
    const write = new EventEmitter(), close = new EventEmitter();
    return { onDidWrite: write.event, onDidClose: close.event, close() {}, open() {
      write.fire((process.env.CODE_GPUI_SIDE ?? 'here') + ' ' + definition.label + '\\r\\n');
      close.fire(4);
    } };
  });
  context.subscriptions.push(tasks.registerTaskProvider(name, { resolveTask: task => task,
    provideTasks: () => [make('shell of ' + name, new ShellExecution('tool', ['two words', '\${env:CODE_GPUI_SIDE}'])), make('own of ' + name, custom)] }));
  context.subscriptions.push(commands.registerCommand(name + '.run', async label => {
    const all = await tasks.fetchTasks({ type: name });
    tasks.onDidEndTaskProcess(({ execution, exitCode }) => say([execution.task.name, exitCode]));
    tasks.onDidEndTask(({ execution }) => say([execution.task.name, execution.task.scope?.uri?.scheme ?? execution.task.scope]));
    await tasks.executeTask(all.find(task => task.name === label));
  }));
};`;

const tasksJson = `{
  // Comments stay.
  "version": "2.0.0",
  "tasks": [
    { "label": "Build", "type": "shell", "command": "make \${env:CODE_GPUI_SIDE}\${env:CODE_GPUI_ONLY_HERE}", "args": ["\${workspaceFolderBasename}", "\${input:what}"],
      "options": { "cwd": "\${workspaceFolder}/sub", "env": { "ONE": "\${env:CODE_GPUI_SIDE}" } }, "group": "build",
      "problemMatcher": { "owner": "box", "fileLocation": ["relative", "\${cwd}"], "pattern": { "regexp": "^(.+):(\\\\d+): (.*)$", "file": 1, "line": 2, "message": 3 } } },
    { "label": "Look", "type": "process", "command": "look", "args": ["\${workspaceFolder}"],
      "problemMatcher": { "owner": "found", "fileLocation": ["search", { "include": ["\${workspaceFolder}"] }], "pattern": { "regexp": "^(.+):(\\\\d+): (.*)$", "file": 1, "line": 2, "message": 3 } } }
  ],
  "inputs": [{ "id": "what", "type": "promptString", "description": "What?" }]
}
`;

test('tasks of a folder on another computer run there', async t => {
  const there = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-'))), files = join(there, 'files');
  const p = project(t);
  t.after(async () => {
    for (const stop of p.hosts) await stop();
    rmSync(there, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  });
  const install = (dir, name, more) => {
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, 'package.json'), JSON.stringify({ publisher: 'test', name, version: '1.0.0', engines: { vscode: '^1.90.0' }, main: './main.js',
      contributes: { commands: [{ command: name + '.run', title: 'Run' }], taskDefinitions: [{ type: name, properties: { label: { type: 'string' } } }] }, ...more }));
    writeFileSync(join(dir, 'main.js'), code);
  };
  const far = join(there, 'far'), copy = join(p.dir, 'copy'), near = join(p.dir, 'near');
  install(far, 'far');
  install(copy, 'far');
  install(near, 'near', { extensionKind: ['ui'] });
  mkdirSync(join(files, '.vscode'), { recursive: true });
  mkdirSync(join(files, 'sub/deep'), { recursive: true });
  writeFileSync(join(files, '.vscode/tasks.json'), tasksJson);
  writeFileSync(join(files, 'sub/a.c'), 'int a;\n');
  writeFileSync(join(files, 'sub/deep/b.c'), 'int b;\n');
  // The same names on this computer must not matter.
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/tasks.json'), '{ "tasks": [{ "label": "Here", "type": "shell", "command": "here" }] }');
  p.env = { CODE_GPUI_TASK_TERMINALS: '1', CODE_GPUI_ONLY_HERE: 'of this computer', CODE_GPUI_WORKSPACE_FOLDERS: '[]', CODE_GPUI_TEST_SERVER: server, CODE_GPUI_TEST_THERE: there,
    CODE_GPUI_RESTRICTED: JSON.stringify({ support: {}, inside: [], remote: 'test+box', granted: true, folder: { uri: address(files), name: 'files' },
      far: { first: 2, extensions: [{ location: address(far), builtin: false }] } }) };
  // Somebody answers the question for the output of a task only at the end.
  let matches = true;
  p.matchers = true;
  p.handle = event => matches && event.placeholder?.startsWith('Select for which kind of errors') && (h.result(event, [0]), true);
  const h = await launch(t, p, fixture, near, copy);
  // Somebody can be faster than the connection.
  h.send({ type: 'task', op: 'pick', group: 'build' });
  h.send({ type: 'there', version: '1.150.0', commit: 'c1c08d4' });
  const early = await h.next('pick');
  assert.ok(early.items.some(({ label }) => label === 'Build'));
  h.result(early, null, false);
  const terminal = async op => {
    let event;
    do event = (await h.next('terminal')).event; while (event.op !== op);
    return event;
  };
  const task = async op => {
    let event;
    do event = (await h.next('task')).event; while (event.op !== op);
    return event;
  };
  const run = (side, label) => h.send({ type: 'command', id: side + '.run', args: [label] });
  const exit = (id, code) => h.send({ type: 'terminal', id, op: 'exit', code });
  const print = (id, text) => h.send({ type: 'terminal', id, op: 'shellOutput', data: Buffer.from(text).toString('base64') });
  const root = displayPath(files);

  // The window tells the shell later than somebody asks for a task.
  run('far', 'shell of far');
  h.send({ type: 'defaultShell', name: 'bash', path: '/bin/bash', args: ['--norc'], env: { PROFILE: 'x' } });
  let confirm = await h.next('taskConfirm');
  assert.equal(displayPath(confirm.cwd), root);
  assert.deepEqual(confirm.command, ['/bin/bash', '--norc', '-c', "tool 'two words' there"]);
  h.result(confirm, true);
  let open = await terminal('open');
  assert.deepEqual([open.shell, open.args, open.env, open.task, displayPath(open.cwd)], ['/bin/bash', ['--norc', '-c', "tool 'two words' there"], { PROFILE: 'x' }, true, root]);
  h.send({ type: 'terminal', id: open.id, op: 'pid', pid: 7 });
  exit(open.id, 3);
  assert.equal((await task('ended')).code, 3);
  assert.deepEqual([await h.message(), await h.message()].map(JSON.stringify).sort(), ['["shell of far","file"]', '["shell of far",3]'].sort());

  // Those of the extensions of this computer run there, too.
  run('near', 'shell of near');
  confirm = await h.next('taskConfirm');
  assert.deepEqual(confirm.command.at(-1), "tool 'two words' there");
  h.result(confirm, true);
  const second = await terminal('open');
  assert.equal(second.replaces, open.id);
  exit(second.id, 0);
  assert.equal((await task('ended')).code, 0);
  assert.equal(await h.message().then(([name]) => name), 'shell of near');

  // An extension can be the program. Each one answers where it runs.
  for (const [side, says] of [['far', 'there'], ['near', 'here']]) {
    run(side, 'own of ' + side);
    confirm = await h.next('taskConfirm');
    assert.deepEqual([confirm.command, JSON.parse(confirm.definition).label], [[], 'own of ' + side]);
    h.result(confirm, true);
    open = await terminal('open');
    assert.equal(open.custom, true);
    assert.equal((await terminal('data')).text, says + ' own of ' + side + '\r\n');
    assert.equal((await task('ended')).code, 4);
  }

  // The file with the tasks is the one over there.
  const choose = async name => {
    h.send({ type: 'task', op: 'pick' });
    const { items } = await h.take(name);
    assert.ok(!items.some(item => item.label === 'Here'));
  };
  await choose('Build');
  h.result(await h.next('pick'), 'a "word"');
  confirm = await h.next('taskConfirm');
  // A variable of this computer has no value over there.
  assert.deepEqual(confirm.command, ['/bin/bash', '--norc', '-c', `'make there' files 'a "word"'`]);
  assert.equal(displayPath(confirm.cwd), join(root, 'sub'));
  h.result(confirm, true);
  open = await terminal('open');
  assert.deepEqual([open.env, displayPath(open.cwd)], [{ PROFILE: 'x', ONE: 'there' }, join(root, 'sub')]);
  h.send({ type: 'terminal', id: open.id, op: 'pid', pid: 8 });
  print(open.id, 'a.c:1: wrong\r\n');
  const found = async owner => {
    for (;;) {
      const item = (await h.next('diagnostics')).items.find(item => item.owner === owner);
      if (item) return [item.path, item.message];
    }
  };
  assert.deepEqual(await found('box'), [address(join(files, 'sub/a.c')), 'wrong']);
  exit(open.id, 1);
  assert.equal((await task('ended')).code, 1);

  // Files are searched over there.
  await choose('Look');
  confirm = await h.next('taskConfirm');
  assert.deepEqual([confirm.command[0], displayPath(confirm.command[1])], ['look', root]);
  h.result(confirm, true);
  open = await terminal('open');
  print(open.id, 'b.c:1: lost\r\n');
  assert.deepEqual(await found('found'), [address(join(files, 'sub/deep/b.c')), 'lost']);
  exit(open.id, 0);
  await task('ended');

  // The Command Prompt gets its line as it is, without a variable that would only exist here.
  h.send({ type: 'defaultShell', name: 'Command Prompt', path: 'cmd.exe', args: [] });
  await choose('Build');
  h.result(await h.next('pick'), 'two words');
  confirm = await h.next('taskConfirm');
  const line = '/d /c ""make there" files "two words""';
  assert.deepEqual(confirm.command, ['cmd.exe', line]);
  h.result(confirm, true);
  open = await terminal('open');
  assert.deepEqual([open.args, open.line, open.env], [[line], true, { ONE: 'there' }]);
  exit(open.id, 0);
  await task('ended');

  // One that starts with the folder belongs to the file as it is over there.
  const file = join(files, '.vscode/tasks.json');
  const write = command => writeFileSync(file, `\uFEFF{ // Stays.
  "tasks": [{ "label": "Watch", "type": "process", "command": "${command}", "problemMatcher": [], "runOptions": { "runOn": "folderOpen" } }] }\n`);
  let token = 0;
  const begin = more => h.send({ type: 'task', op: 'folderOpen', token: ++token, folder: 0, index: 0, label: 'Watch', configPath: address(file),
    digest: createHash('sha256').update(readFileSync(file)).digest('hex'), ...more });
  write('watch');
  begin({ digest: 'old' });
  await task('folderReviewed');
  assert.ok(!h.pendingTypes().includes('taskConfirm'));
  begin();
  confirm = await h.next('taskConfirm');
  assert.deepEqual(confirm.command, ['watch']);
  write('other');
  h.result(confirm, true);
  await task('folderReviewed');
  begin();
  // The one before didn't start.
  confirm = await h.next('taskConfirm');
  assert.deepEqual([confirm.folderToken, confirm.command], [token, ['other']]);
  assert.match(confirm.source, /^Folder open · /);
  h.result(confirm, true);
  open = await terminal('open');
  assert.equal(open.shell, 'other');
  exit(open.id, 0);
  await task('ended');

  // What somebody chooses for the output of a task goes into the file over there.
  writeFileSync(file, '{\n  // Stays.\n  "tasks": [{ "label": "Quiet", "type": "process", "command": "quiet" }]\n}\n');
  h.send({ type: 'task', op: 'pick' });
  matches = false;
  await h.take('Quiet');
  await h.take('Never scan the task output for this task');
  confirm = await h.next('taskConfirm');
  h.result(confirm, false);
  const shown = await h.next('open');
  assert.equal(shown.path, address(file));
  h.send({ type: 'document', path: shown.path, version: 1, languageId: 'jsonc', text: readFileSync(file, 'utf8'), active: true });
  h.result(shown);
  await h.next('selection');
  assert.match(readFileSync(file, 'utf8'), /^{\n  \/\/ Stays\.\n[^]*"command": "quiet",\s*"problemMatcher": \[\]/);
  await h.stop();
});

test('a computer without an extension host says so instead of starting a task', async t => {
  const there = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-'))), files = join(there, 'files');
  const p = project(t);
  t.after(async () => {
    for (const stop of p.hosts) await stop();
    rmSync(there, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  });
  mkdirSync(join(files, '.vscode'), { recursive: true });
  writeFileSync(join(files, '.vscode/tasks.json'), tasksJson);
  p.env = { CODE_GPUI_TASK_TERMINALS: '1', CODE_GPUI_WORKSPACE_FOLDERS: '[]', CODE_GPUI_TEST_SERVER: server, CODE_GPUI_TEST_THERE: there,
    CODE_GPUI_RESTRICTED: JSON.stringify({ support: {}, inside: [], remote: 'test+box', granted: true, folder: { uri: address(files), name: 'files' } }) };
  const h = await launch(t, p, fixture);
  h.send({ type: 'task', op: 'pick', group: 'build' });
  h.send({ type: 'there' });
  assert.equal((await h.told()).text, 'Tasks need an extension host on the other computer, and none runs there.');
  await h.stop();
});
