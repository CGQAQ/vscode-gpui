import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

test('tasks for a new worktree run in it, and each asks first', async t => {
  const p = project(t), tree = join(p.dir, 'fix it');
  for (const folder of [join(p.root, '.vscode'), tree]) mkdirSync(folder, { recursive: true });
  const task = (label, more) => ({ label, type: 'process', command: process.execPath,
    args: ['-e', `require("node:fs").writeFileSync("${label}", "ok")`], options: { cwd: '${workspaceFolder}/sub' }, ...more });
  const runOptions = { runOn: 'worktreeCreated' };
  writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({ version: '2.0.0', tasks: [
    task('denied', { runOptions }), task('manual'), task('folder', { runOptions: { runOn: 'folderOpen' } }),
    task('install', { runOptions, dependsOn: 'manual', presentation: { reveal: 'always' } }),
    { label: 'both', dependsOn: ['manual'], runOptions },
  ] }));
  const h = await launch(t, p);
  h.send({ type: 'task', op: 'worktreeCreated', path: tree });
  const denied = await h.next('taskConfirm');
  assert.deepEqual([denied.name, denied.cwd, denied.more], ['denied', tree, false]);
  h.result(denied, false);
  const install = await h.next('taskConfirm');
  assert.deepEqual([install.name, install.cwd], ['install', tree]);
  h.result(install, true);
  const seen = [];
  for (let ended; !ended || !seen.some(({ op }) => op === 'log');) {
    const { event } = await h.next('task');
    seen.push(event);
    if (event.op !== 'ended' || event.cancelled) continue;
    assert.equal(event.code, 0, event.error);
    ended = true;
  }
  assert.match(seen.find(({ op }) => op === 'log').text, /^Skipped task 'both' because it could not be retargeted to worktree/);
  assert.equal(readFileSync(join(tree, 'install'), 'utf8'), 'ok');
  for (const name of ['denied', 'manual', 'folder']) assert.ok(!existsSync(join(tree, name)));
  await h.stop();
});
