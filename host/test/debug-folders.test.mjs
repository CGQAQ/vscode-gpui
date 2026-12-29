import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const config = { name: 'Launch', type: 'inline', request: 'launch', program: '${workspaceFolder}/test.js' };

async function setup(t, configs = [], shared = []) {
  const p = project(t);
  const second = join(p.root, 'package');
  const file = join(p.dir, 'Team.code-workspace');
  const roots = [{ path: p.root, name: 'App' }, { path: second, name: 'Engine' }];
  for (const [i, root] of roots.entries()) {
    mkdirSync(join(root.path, '.vscode'), { recursive: true });
    if (configs[i]) writeFileSync(join(root.path, '.vscode', 'launch.json'), JSON.stringify({ configurations: configs[i] }));
  }
  const path = join(second, 'test.js');
  writeFileSync(path, 'test');
  writeFileSync(file, '{// JSONC\n"folders":' + JSON.stringify(roots)
    + ',"launch": {"configurations":' + JSON.stringify(shared) + ',},}');
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(roots), CODE_GPUI_WORKSPACE_FILE: file };
  const h = await launch(t, p, resolve('test/inline-debug'));
  async function pick(active = path) {
    h.send({ type: 'debug', action: 'start', browses: true, file: active });
    const picker = await h.next('pick');
    return { ...picker, items: picker.items.filter(({ group }) => ['Most Recent', 'launch.json'].includes(group)) };
  }
  async function start(picker, index) {
    if (picker) h.result(picker, index);
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === 'state' && update.status === 'running') break;
    }
    h.command('inline.scope');
    return h.message();
  }
  return { h, p, second, path, pick, start };
}

test('nested root first, duplicate launch names, scoped variables and matching providers', async t => {
  const { h, p, second, path, pick, start } = await setup(t, [[config], [{
    ...config, cwd: 'build', args: [
      '${workspaceFolder:App}', '${workspaceFolderBasename}', '${fileWorkspaceFolder}',
      '${relativeFile}', '${relativeFile:App}', '${relativeFileDirname}', '${cwd}',
    ],
  }]]);
  const picker = await pick();
  assert.equal(picker.items.length, 2);
  assert.deepEqual(picker.items.map(item => item.label), ['Launch', 'Launch']);
  assert.match(picker.items[0].description, /^Engine · /);
  assert.match(picker.items[1].description, /^App · /);
  const info = await start(picker, 0);
  assert.equal(info.folder, 'Engine');
  assert.equal(info.rawScope, 'Engine');
  assert.equal(info.unresolved, true);
  assert.equal(info.resolvedScope, 'Engine');
  assert.equal(info.after, path);
  assert.equal(info.program, path);
  assert.equal(info.cwd, join(second, 'build'));
  assert.deepEqual(info.args, [p.root, 'package', second, 'test.js', join('package', 'test.js'), '.', second]);
  await h.stop();
});

test('workspace-level launch keeps an unscoped session and resolves named roots', async t => {
  const { h, path, pick, start, p } = await setup(t, [], [{
    ...config, program: '${workspaceFolder:Engine}/test.js', cwd: '${workspaceFolder:App}',
  }]);
  const picker = await pick();
  assert.match(picker.items[0].description, /^Workspace · /);
  const info = await start(picker, 0);
  assert.equal(info.folder, null);
  assert.equal(info.rawScope, null);
  assert.equal(info.resolvedScope, null);
  assert.equal(info.program, path);
  assert.equal(info.cwd, p.root);
  await h.stop();
});

test('parallel configurations in different folders do not count as duplicates', async t => {
  const { h, pick, start } = await setup(t, [[config], [config]]);
  assert.equal((await start(await pick(), 0)).folder, 'Engine');
  assert.equal((await start(await pick(), 1)).folder, 'App');
  // Launch the original folder again. The warning must refer to that
  // session rather than the similarly named active one.
  h.result(await pick(), 1);
  const warning = await h.next('pick');
  assert.equal(warning.title, 'Launch is already running');
  h.result(warning, undefined, false);
  h.command('inline.inspectSessions');
  assert.deepEqual((await h.message()).map(s => s.active), [false, true]);
  await h.stop();
});

test('an extension starts the configuration of a folder without a question', async t => {
  const { h, second, path, start } = await setup(t, [[config], [config]], [config]);
  h.command('inline.startSecond');
  const info = await start();
  assert.equal(info.folder, 'Engine');
  assert.equal(info.program, path);
  assert.equal(info.cwd, second);
  await h.stop();
});

test('initial configuration providers receive each folder, preserving the active file', async t => {
  const { h, pick, start, path, p } = await setup(t);
  const picker = await pick();
  assert.equal(picker.items.length, 2);
  const info = await start(picker, 1);
  assert.equal(info.folder, 'App');
  assert.equal(info.program, path);
  assert.equal(info.cwd, p.root);
  await h.stop();
});

test('unknown named variables cannot silently fall back to the primary folder', async t => {
  const { h, pick } = await setup(t, [[{ ...config, program: '${workspaceFolder:Missing}/test.js' }]]);
  h.result(await pick(), 0);
  assert.match((await h.next('error')).text, /Unknown workspace folder: Missing/);
  await h.stop('Error: Unknown workspace folder: Missing');
});

test('unscoped workspace launch requires an explicit workspace folder variable', async t => {
  const { h, pick } = await setup(t, [], [config]);
  h.result(await pick(), 0);
  const text = "Variable workspaceFolder can not be resolved in a multi folder workspace. Scope this variable using ':' and a workspace folder name.";
  assert.ok((await h.next('error')).text.includes(text));
  await h.stop('Error: ' + text);
});

test('selected root and active file root stay distinct during launch', async t => {
  const { h, pick, start, p, second } = await setup(t, [[{
    ...config, args: ['${fileWorkspaceFolder}', '${fileWorkspaceFolderBasename}', '${relativeFile}'],
  }]]);
  const info = await start(await pick(), 0);
  assert.equal(info.folder, 'App');
  assert.equal(info.cwd, p.root);
  assert.deepEqual(info.args, [second, 'package', join('package', 'test.js')]);
  await h.stop();
});
