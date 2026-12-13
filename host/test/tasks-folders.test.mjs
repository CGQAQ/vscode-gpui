import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

function fixture(t, app, library, shared) {
  const p = project(t);
  const second = join(p.dir, 'second project');
  const folders = [{ name: 'App', path: p.root }, { name: 'Library', path: second }];
  const file = join(p.dir, 'Team.code-workspace');
  for (const [index, { path }] of folders.entries()) {
    mkdirSync(join(path, '.vscode'), { recursive: true });
    writeFileSync(join(path, '.vscode/tasks.json'), JSON.stringify({ tasks: index ? library : app }));
  }
  writeFileSync(file, '{\n// shared tasks\n"folders":' + JSON.stringify(folders) +
    ', "tasks":' + JSON.stringify({ version: '2.0.0', tasks: shared }) + ',\n}');
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(folders), CODE_GPUI_WORKSPACE_FILE: file };
  return { ...p, second };
}

const command = (label, options) => ({
  label, type: 'process', command: process.execPath, args: ['-e', 'console.log(process.cwd())'], ...options,
});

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

test('task API reports all scopes and executes the selected folder and workspace-file tasks', async t => {
  const check = command('check');
  const p = fixture(t, [check], [check], [command('shared', { options: { cwd: '${workspaceFolder:Library}' } })]);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'scope', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: './index.cjs',
    contributes: { commands: [{ command: 'scope.run', title: 'Run' }] },
  }));
  const activate = function () {
    const v = require('vscode');
    v.commands.registerCommand('scope.run', async () => {
      const tasks = await v.tasks.fetchTasks({ type: 'process' });
      const scopes = tasks.map(task => [task.name, task.scope === v.TaskScope.Workspace ? 'shared' : task.scope.name]);
      v.window.showInformationMessage(JSON.stringify(scopes));
      await v.tasks.executeTask(tasks.find(task => task.scope.name === 'Library'));
    });
  };
  writeFileSync(join(p.dir, 'index.cjs'), 'exports.activate = ' + activate.toString());
  const h = await launch(t, p, p.dir);
  h.command('scope.run');
  assert.deepEqual(await h.message(), [['check', 'App'], ['check', 'Library'], ['shared', 'shared']]);
  const folder = await h.next('taskConfirm');
  assert.equal(folder.cwd, p.second);
  h.result(folder, true);
  assert.equal(await finish(h), p.second);
  h.send({ type: 'task', op: 'pick' });
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(i => i.description), [
    'App · .vscode/tasks.json', 'Library · .vscode/tasks.json', 'Team.code-workspace',
  ]);
  h.result(pick, 2);
  const shared = await h.next('taskConfirm');
  assert.equal(shared.cwd, p.second);
  h.result(shared, true);
  assert.equal(await finish(h), p.second);
  await h.stop();
});

test('default build reviews its own dependency and resolves folder variables before execution', async t => {
  const prepare = command('prepare', { hide: true });
  const build = command('build', {
    group: { kind: 'build', isDefault: true }, dependsOn: 'prepare',
    args: ['-e', 'console.log(process.env.ROOT, ...process.argv.slice(1))', '${workspaceFolder}', '${workspaceFolder:App}'],
    options: { cwd: '.vscode', env: { ROOT: '${workspaceFolderBasename:App}' } },
  });
  const p = fixture(t, [prepare, command('build', { group: 'build' })], [prepare, build], []);
  const h = await launch(t, p);
  h.send({ type: 'task', op: 'pick', group: 'build' });
  const first = await h.next('taskConfirm');
  assert.equal(first.cwd, p.second);
  assert.equal(first.name, 'prepare');
  h.result(first, true);
  const last = await h.next('taskConfirm');
  assert.equal(last.cwd, join(p.second, '.vscode'));
  assert.deepEqual(last.command.slice(-2), [p.second, p.root]);
  h.result(last, true);
  assert.ok((await finish(h)).endsWith('project ' + p.second + ' ' + p.root));
  await h.stop();
});

test('invalid folder task files and missing named roots do not run a task in the wrong folder', async t => {
  const p = fixture(t, [], [command('bad', { options: { cwd: '${workspaceFolder:missing}' } })], []);
  writeFileSync(join(p.root, '.vscode/tasks.json'), '{');
  const h = await launch(t, p);
  h.send({ type: 'task', op: 'pick' });
  assert.match((await h.next('message')).text, /tasks.json: Invalid JSONC/);
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(i => i.label), ['bad']);
  h.result(pick, 0);
  assert.match((await h.next('error')).text, /Unknown workspace folder: missing/);
});

test('same-name problem matchers keep diagnostics separate across folders', async t => {
  const lint = command('lint', {
    args: ['-e', "console.log('index.ts(1,1): error TS123: Fail')"],
    problemMatcher: { base: '$tsc', fileLocation: ['relative', '${workspaceFolder}'] },
  });
  const p = fixture(t, [lint], [lint], []);
  const h = await launch(t, p);
  for (const index of [0, 1]) {
    h.send({ type: 'task', op: 'pick' });
    h.result(await h.next('pick'), index);
    h.result(await h.next('taskConfirm'), true);
    await finish(h);
    const { items } = await h.next('diagnostics');
    assert.deepEqual(items.map(i => i.path), [p.root, p.second].slice(0, index + 1).map(root => join(root, 'index.ts')));
  }
  await h.stop();
});

test('folder-local test defaults follow the active editor and still require review', async t => {
  const unit = command('unit', { group: { kind: 'test', isDefault: true } });
  const p = fixture(t, [unit], [unit], []);
  const h = await launch(t, p);
  const path = join(p.second, 'source.js');
  h.send({ type: 'document', path, version: 1, languageId: 'javascript', text: '', active: true, dirty: false });
  h.send({ type: 'task', op: 'pick', group: 'test' });
  const review = await h.next('taskConfirm');
  assert.equal(review.name, 'unit');
  assert.equal(review.cwd, p.second);
  h.result(review, false);
  await h.stop();
});
