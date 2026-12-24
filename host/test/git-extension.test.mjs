import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, renameSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { gitWindow } from './git-window.mjs';
import { launch, project } from './helpers.mjs';

const consumer = 'test/git-fixture';
const builtin = { CODE_GPUI_BUILTIN_GIT: '1' };
const inspect = h => { h.command('fixture.git.inspect'); return h.message(); };
async function until(h, fits) {
  for (let tries = 0; ; tries++) {
    const state = await inspect(h);
    if (fits(state)) return state;
    assert.ok(tries < 100, JSON.stringify(state));
    await new Promise(resolve => setTimeout(resolve, 50));
  }
}
const refresh = h => { h.command('fixture.git.refresh'); return h.message(); };
const changed = async (h, root) => assert.deepEqual(await h.next('gitRepositoryChanged'), {
  type: 'gitRepositoryChanged', root,
});

test('Git state reaches an extension consumer and the pinned Git RPC listener', async t => {
  const w = await gitWindow(t, { files: [consumer] });
  const { h } = w;
  await w.commit();
  assert.equal(await refresh(h), 'Nothing is open');
  const initial = await inspect(h);
  assert.deepEqual(initial, {
    name: 'Code GPUI Git', branch: 'main', commit: w.git('rev-parse', 'HEAD'), roots: [w.root],
    changes: 0, opened: 0, closed: 0, same: true, lookup: true, staged: [], work: [], merge: [],
  });
  w.write('test.js', 'changed');
  assert.equal(await refresh(h), 'refreshed');
  await changed(h, w.root);
  const next = await inspect(h);
  assert.ok(next.changes >= 1);
  assert.deepEqual(next, { ...initial, changes: next.changes, work: [[w.path, 5]] });
  h.command('fixture.git.dispose');
  assert.equal(await h.message(), next.changes);
  await h.stop();
});

test('an installed Git provider wins and delivers HEAD changes for a linked worktree', async t => {
  const p = project(t);
  const root = join(p.dir, 'linked');
  const git = (folder, ...args) => execFileSync('git', [
    '-c', 'core.hooksPath=/dev/null', '-c', 'user.name=Test', '-c', 'user.email=test@example.invalid',
    '-c', 'commit.gpgSign=false', ...args,
  ], { cwd: folder, encoding: 'utf8' }).trim();
  git(p.root, 'init', '--template=', '-b', 'main');
  git(p.root, 'add', 'test.js');
  git(p.root, 'commit', '-qm', 'base');
  git(p.root, 'worktree', 'add', '-q', '--detach', root);
  const h = await launch(t, { ...p, root, env: builtin }, consumer, 'test/git-provider-fixture');
  const initial = await inspect(h);
  assert.equal(initial.name, 'Installed test Git provider');
  assert.equal(initial.commit, git(p.root, 'rev-parse', 'HEAD'));
  assert.deepEqual(initial.roots, [root]);
  writeFileSync(join(root, 'test.js'), 'changed');
  git(root, 'commit', '-qam', 'in linked checkout');
  h.command('fixture.git.refresh');
  assert.equal(await h.message(), 'refreshed');
  await changed(h, root);
  const next = await inspect(h);
  assert.equal(next.changes, 1);
  assert.equal(next.commit, git(root, 'rev-parse', 'HEAD'));
  assert.notEqual(next.commit, initial.commit);
  assert(!h.pendingTypes().includes('gitRepositories'));
  await h.stop();
});

test('disabling Git also disables the local fallback', async t => {
  const p = project(t);
  const env = { ...builtin, CODE_GPUI_DISABLED_EXTENSIONS: '["vscode.git"]' };
  const h = await launch(t, { ...p, env }, consumer, 'test/git-provider-fixture');
  assert.equal(await inspect(h), null);
  assert(!h.pendingTypes().includes('gitRepositories'));
  await h.stop();
});

test('live folder edits close removed repositories and keep the others', async t => {
  const w = await gitWindow(t, { files: [consumer] });
  const { h } = w;
  await w.commit();
  const extra = join(w.dir, 'extra');
  mkdirSync(extra);
  w.gitIn(extra, 'init', '--template=', '-b', 'other');
  const initial = await inspect(h);
  const [first, second] = [w.root, extra].map(path => ({ path, name: path }));
  w.seen.roots = [w.root, extra];
  h.send({ type: 'workspaceChanged', revision: 1, folders: [first, second] });
  const both = await until(h, state => state.roots.length === 2);
  assert.deepEqual(both, { ...initial, roots: [w.root, extra], changes: both.changes, opened: 1 });

  // What the window still says about a folder that has gone does not count.
  w.seen.roots = [extra];
  h.send({ type: 'workspaceChanged', revision: 2, folders: [second] });
  const left = await until(h, state => state.roots.length === 1);
  assert.deepEqual([left.roots, left.branch, left.same, left.opened, left.closed], [[extra], 'other', false, 1, 1]);
  assert.equal(await refresh(h), 'Repository not initialized');
  await h.stop();
});

test('replacing a trusted root while a status request runs discards the result', async t => {
  const w = await gitWindow(t, { files: [consumer] });
  const { h } = w;
  await w.commit();
  assert.deepEqual((await inspect(h)).roots, [w.root]);
  const old = join(w.dir, 'previous');
  renameSync(w.root, old);
  mkdirSync(w.root);
  w.seen.roots = [];
  w.updated();
  await refresh(h);
  const after = await until(h, state => !state.roots.length);
  assert.deepEqual([after.closed, after.branch, after.changes], [1, undefined, 0]);
  assert.equal(await refresh(h), 'Repository not initialized');
  await h.stop();
});
