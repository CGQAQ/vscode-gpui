import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, renameSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const consumer = 'test/git-fixture';
const builtin = { CODE_GPUI_BUILTIN_GIT: '1' };
const inspect = h => { h.command('fixture.git.inspect'); return h.message(); };
const snapshot = (root, changes = []) => ({ root, branch: 'main', changes });
const changed = async (h, root) => assert.deepEqual(await h.next('gitRepositoryChanged'), {
  type: 'gitRepositoryChanged', root,
});

test('native Git state reaches an extension consumer and the pinned Git RPC listener', async t => {
  const p = project(t);
  const h = await launch(t, { ...p, env: builtin }, consumer);
  h.result(await h.next('gitRepositories'), [snapshot(p.root), snapshot(p.dir)]);
  const initial = await inspect(h);
  assert.deepEqual(initial, {
    name: 'Code GPUI Git (read-only)', readOnly: true, branch: 'main', roots: [p.root],
    changes: 0, opened: 0, closed: 0, same: true, lookup: true,
    staged: [], work: [], untracked: [], merge: [],
  });
  const row = snapshot(p.root, [
    { path: 'test.js', staged: true, status: 'A' }, { path: 'test.js', staged: false, status: 'M' },
    { path: 'other', status: 'U' }, { path: 'conflict', status: 'UU' },
    { path: '../outside', status: 'U' }, { path: '.git/config', status: 'U' },
  ]);
  h.send({ type: 'gitUpdated' });
  h.result(await h.next('gitRepositories'), [row]);
  await changed(h, p.root);
  assert.deepEqual(await inspect(h), {
    ...initial, changes: 1, staged: [[p.path, 1]], work: [[p.path, 5]],
    untracked: [[join(p.root, 'other'), 7]], merge: [[join(p.root, 'conflict'), 18]],
  });
  h.command('fixture.git.refresh');
  h.result(await h.next('gitRepositories'), [row]);
  assert.equal(await h.message(), 'refreshed');
  h.command('fixture.git.dispose');
  assert.equal(await h.message(), 1);
  assert(!h.pendingTypes().includes('gitRepositoryChanged'));
  h.command('fixture.git.refresh');
  h.result(await h.next('gitRepositories'), [{ ...row, revision: 'changed' }]);
  await changed(h, p.root);
  assert.equal(await h.message(), 'refreshed');
  assert.equal((await inspect(h)).changes, 1);
  await h.stop();
});

test('extensions see the remotes and how far a branch is from its own', async t => {
  const p = project(t);
  const h = await launch(t, { ...p, env: builtin }, consumer);
  const upstream = { remote: 'origin', name: 'main' };
  const row = {
    ...snapshot(p.root), upstream, ahead: 2, behind: 1,
    remotes: [{ name: 'origin', fetchUrl: '/a', pushUrl: '/a' }, { name: 'two', fetchUrl: '/b', pushUrl: 'no_push' }],
  };
  h.result(await h.next('gitRepositories'), [row]);
  const state = await inspect(h);
  assert.deepEqual([state.upstream, state.apart], [upstream, [1, 2]]);
  assert.deepEqual(state.remotes, [{ ...row.remotes[0], isReadOnly: false }, { ...row.remotes[1], isReadOnly: true }]);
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

test('live folder edits retain listeners on unchanged roots and close removed repositories', async t => {
  const p = project(t);
  const extra = join(p.dir, 'extra');
  mkdirSync(extra);
  const h = await launch(t, { ...p, env: builtin }, consumer);
  h.result(await h.next('gitRepositories'), [snapshot(p.root)]);
  const initial = await inspect(h);
  const first = { path: p.root, name: 'Main' };
  const second = { path: extra, name: 'Other' };
  h.send({ type: 'workspaceChanged', revision: 1, folders: [first, second] });
  const row = { ...snapshot(p.root), branch: 'topic' };
  h.result(await h.next('gitRepositories'), [row, snapshot(extra)]);
  await changed(h, p.root);
  assert.deepEqual(await inspect(h), {
    ...initial, roots: [p.root, extra], branch: 'topic', changes: 1, opened: 1,
  });
  h.send({ type: 'workspaceChanged', revision: 2, folders: [second] });
  h.result(await h.next('gitRepositories'), [snapshot(p.root), { ...snapshot(extra), branch: 'other' }]);
  await changed(h, extra);
  h.command('fixture.git.refresh');
  assert.equal(await h.message(), 'Repository is closed');
  assert.deepEqual(await inspect(h), {
    ...initial, roots: [extra], same: false, branch: 'other', changes: 1, opened: 1, closed: 1,
  });
  assert(!h.pendingTypes().includes('gitRepositoryChanged'));
  await h.stop();
});

test('replacing a trusted root while a status request runs discards the result', async t => {
  const p = project(t);
  const h = await launch(t, { ...p, env: builtin }, consumer);
  h.result(await h.next('gitRepositories'), [snapshot(p.root)]);
  await inspect(h);
  h.command('fixture.git.refresh');
  const pending = await h.next('gitRepositories');
  renameSync(p.root, join(p.dir, 'previous'));
  mkdirSync(p.root);
  h.result(pending, [{ ...snapshot(p.root), branch: 'untrusted' }]);
  await h.message();
  const after = await inspect(h);
  assert.deepEqual(after.roots, []);
  assert.equal(after.closed, 1);
  assert.equal(after.changes, 0);
  assert(!h.pendingTypes().includes('gitRepositoryChanged'));
  await h.stop();
});
