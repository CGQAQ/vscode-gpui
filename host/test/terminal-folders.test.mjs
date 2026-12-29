import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { launch, project } from './helpers.mjs';

function workspace(t) {
  const p = project(t);
  const second = join(p.dir, 'second project');
  const nested = join(second, 'nested');
  mkdirSync(nested, { recursive: true });
  const folders = [{ name: 'App', path: p.root }, { name: 'Library', path: second }, { name: 'Nested', path: nested }];
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(folders) };
  return { ...p, second, nested, folders };
}

test('extension process terminals resolve active, named and nested folders with scoped collections', async t => {
  const p = workspace(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'terminals', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: './index.cjs',
    contributes: { commands: [{ command: 'test.cwd', title: 'Terminal' }] },
  }));
  const activate = function (context) {
    const v = require('vscode');
    for (const workspaceFolder of v.workspace.workspaceFolders) {
      context.environmentVariableCollection.getScoped({ workspaceFolder }).replace('TEST_SCOPE', workspaceFolder.name);
    }
    v.commands.registerCommand('test.cwd', (path, literal, strictEnv) => {
      const cwd = literal ? v.Uri.file(path) : path;
      v.window.createTerminal({ name: 'Test', cwd, strictEnv }).show();
    });
  };
  writeFileSync(join(p.dir, 'index.cjs'), 'exports.activate = ' + activate.toString());
  const h = await launch(t, p, p.dir);
  async function inspect(args, cwd, scope) {
    h.send({ type: 'command', id: 'test.cwd', args });
    const { event } = await h.next('terminal');
    assert.equal(event.op, 'open');
    assert.equal(event.cwd, cwd);
    assert.deepEqual(event.env, scope ? { TEST_SCOPE: scope } : {});
    assert.equal((await h.next('terminal')).event.op, 'show');
  }
  await inspect([], p.root, 'App');
  h.send({ type: 'document', path: join(p.second, 'test.js'), version: 1, text: '', languageId: 'javascript', active: true });
  await inspect([], p.second, 'Library');
  await inspect(['nested'], p.nested, 'Nested');
  await inspect(['${workspaceFolder:App}'], p.root, 'App');
  await inspect(['${workspaceFolder}/nested'], p.nested, 'Nested');
  await inspect(['${workspaceFolder:Library}', false, true], p.second);
  const literal = join(p.second, '${workspaceFolder:App}');
  await inspect([literal, true], literal, 'Library');
  h.send({ type: 'command', id: 'test.cwd', args: ['${workspaceFolder:Missing}'] });
  assert.match((await h.next('message')).text, /Unknown workspace folder: Missing/);
  await inspect([], p.second, 'Library');
  await h.stop();
});

test('a contributed terminal profile uses the chosen root and respects cancellation', async t => {
  const p = workspace(t);
  const h = await launch(t, p, resolve('test/profile-fixture'));
  const start = more => h.send({
    type: 'command', id: 'workbench.action.terminal.newWithProfile',
    args: [{ id: 'fixture.process', extension: 'gpui.profile-fixture', ...more }],
  });
  for (const cancel of [true, false]) {
    start();
    const pick = await h.next('pick');
    assert.deepEqual(pick.items, p.folders.map(({ name, path }, handle) => ({ handle, label: name, description: path })));
    h.result(pick, 1, !cancel);
  }
  const { event } = await h.next('terminal');
  assert.equal(event.op, 'open');
  assert.equal(event.cwd, p.second);
  assert.equal((await h.next('terminal')).event.op, 'show');
  // The window can know the folder already.
  start({ folder: String(pathToFileURL(p.root)) });
  assert.equal((await h.next('terminal')).event.cwd, p.root);
  assert.equal((await h.next('terminal')).event.op, 'show');
  await h.stop();
});
