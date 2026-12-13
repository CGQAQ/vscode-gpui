import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

function setup(t) {
  const p = project(t);
  const roots = [p.root, join(p.dir, 'Second folder')];
  const file = join(p.dir, 'Team.code-workspace');
  const folders = roots.map((path, i) => ({ name: ['First', 'Second'][i], path }));
  const task = { label: 'Start', type: 'process', command: process.execPath,
    args: ['-e', 'require("node:fs").writeFileSync("started", "ok")'], runOptions: { runOn: 'folderOpen' } };
  const paths = roots.map(dir => {
    mkdirSync(join(dir, '.vscode'), { recursive: true });
    const path = join(dir, '.vscode', 'tasks.json');
    writeFileSync(path, '\uFEFF{ // startup\n"tasks":' + JSON.stringify([task,
      { ...task, label: 'Manual', runOptions: {} }]) + ',\n}');
    return path;
  });
  const shared = { ...task, options: { cwd: '${workspaceFolder:Second}' } };
  writeFileSync(file, JSON.stringify({ folders, tasks: { tasks: [shared] } }));
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(folders), CODE_GPUI_WORKSPACE_FILE: file };
  const start = (token, folder, index = 0, label = 'Start') => ({
    type: 'task', op: 'folderOpen', token, folder, index, label,
    configPath: folder === null ? file : paths[folder],
    digest: createHash('sha256').update(readFileSync(folder === null ? file : paths[folder])).digest('hex'),
  });
  return { p, roots, paths, start };
}

async function complete(h, token, execute = false) {
  let resolved = false, ended = !execute;
  do {
    const { event } = await h.next('task');
    if (event.op === 'folderReviewed') {
      assert.equal(event.token, token);
      resolved = true;
    }
    if (!execute) assert.notEqual(event.op, 'started');
    if (event.op === 'ended' && execute) {
      assert.equal(event.code, 0, event.error);
      ended = true;
    }
  } while (!resolved || !ended);
}

test('same-name folder and workspace startup tasks require a separate command review and ignore replay', async t => {
  const { p, roots, start } = setup(t);
  const h = await launch(t, p);
  const denied = start(1, 1);
  h.send(denied);
  const request = await h.next('taskConfirm');
  assert.equal(request.folderToken, 1);
  assert.equal(request.cwd, roots[1]);
  assert.match(request.source, /Folder open · Second/);
  h.result(request, false);
  await complete(h, 1);
  h.send(denied);
  h.send(start(2, null));
  const shared = await h.next('taskConfirm');
  assert.equal(shared.folderToken, 2);
  assert.equal(shared.cwd, roots[1]);
  assert.ok(roots.every(dir => !existsSync(join(dir, 'started'))));
  h.result(shared, true);
  await complete(h, 2, true);
  assert.equal(readFileSync(join(roots[1], 'started'), 'utf8'), 'ok');
  assert.ok(!existsSync(join(roots[0], 'started')));
  await h.stop();
});

test('changed, manual or unavailable folder startup tasks never execute', async t => {
  const { p, paths, roots, start } = setup(t);
  const h = await launch(t, p);
  for (const event of [start(1, 0, 1, 'Manual'), { ...start(2, 0), digest: 'old' },
    { ...start(3, 0), folder: 1 }]) {
    h.send(event);
    await complete(h, event.token);
    assert.ok(!h.pendingTypes().includes('taskConfirm'));
  }
  h.send(start(4, 0));
  const request = await h.next('taskConfirm');
  assert.equal(request.cwd, roots[0]);
  writeFileSync(paths[0], '{"tasks":[]}');
  h.result(request, true);
  await complete(h, 4);
  assert.ok(roots.every(dir => !existsSync(join(dir, 'started'))));
  await h.stop();
});

test('startup commands and dependencies each keep their own approval and launch context', async t => {
  const { p, paths, roots, start } = setup(t);
  writeFileSync(paths[0], JSON.stringify({ tasks: [
    { label: 'Start', dependsOn: 'prepare', runOptions: { runOn: 'folderOpen' } },
    { label: 'prepare', type: 'process', command: 'node', args: ['${command:untrusted}'] },
  ] }));
  const h = await launch(t, p, resolve('../examples/tasks-extension'));
  h.send(start(1, 0));
  const request = await h.next('taskConfirm');
  assert.equal(request.inputCommand, true);
  assert.equal(request.folderToken, 1);
  assert.equal(request.name, 'prepare');
  assert.equal(request.cwd, roots[0]);
  h.result(request, false);
  await complete(h, 1);
  await h.stop();
});

test('a removed folder withdraws the pending approval, even when an identical task remains', async t => {
  const { p, roots, start } = setup(t);
  const h = await launch(t, p);
  h.send(start(1, 0));
  const request = await h.next('taskConfirm');
  h.send({ type: 'workspaceChanged', revision: 1, folders: [{ path: roots[1], name: 'Second' }] });
  await complete(h, 1);
  h.result(request, true);
  h.send(start(2, 0));
  await complete(h, 2);
  assert.ok(!h.pendingTypes().includes('taskConfirm'));
  assert.ok(roots.every(dir => !existsSync(join(dir, 'started'))));
  await h.stop();
});

test('only configured provider definitions can opt in and resolved commands still need approval', async t => {
  const { p, paths, start } = setup(t);
  writeFileSync(paths[1], JSON.stringify({ tasks: [{
    type: 'gpui-greeting', text: 'configured', label: 'Start', runOptions: { runOn: 'folderOpen' },
  }] }));
  const h = await launch(t, p, resolve('../examples/tasks-extension'));
  h.send(start(1, 1));
  const request = await h.next('taskConfirm');
  assert.equal(request.folderToken, 1);
  assert.equal(request.command.at(-1), 'configured');
  h.result(request, false);
  await complete(h, 1);
  await h.stop();
});
