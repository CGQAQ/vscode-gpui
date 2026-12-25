import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fileUri, fsPath } from './helpers.mjs';
import { gitWindow } from './git-window.mjs';

test('the state of a repository is what Git says, with an event for each change', async t => {
  const w = await gitWindow(t);
  w.write('b.txt', 'two\n'.repeat(20));
  w.write('conflict', 'one\n');
  await w.commit();
  const all = () => w.run(async ({ api, kept }) => {
    const [repository] = api.repositories;
    if (!kept.repository) {
      Object.assign(kept, { repository, changes: 0 });
      repository.state.onDidChange(() => kept.changes++);
    }
    const { state } = repository;
    const list = name => state[name].map(({ uri, originalUri, renameUri, status }) =>
      [uri, originalUri, renameUri].map(uri => uri?.path.split('/').pop()).concat(status));
    return {
      name: state.HEAD?.name, commit: state.HEAD?.commit, apart: [state.HEAD?.ahead, state.HEAD?.behind], upstream: state.HEAD?.upstream,
      changes: kept.changes, same: kept.repository === repository, refs: state.refs, kind: repository.kind,
      merge: list('mergeChanges'), index: list('indexChanges'), work: list('workingTreeChanges'), untracked: list('untrackedChanges'),
      remotes: state.remotes, worktrees: state.worktrees.map(({ ref, main }) => [ref, main]), rebase: state.rebaseCommit?.message,
    };
  });
  const opened = await w.run(async ({ api, uri, args }) => {
    const states = [];
    api.onDidChangeState(state => states.push(state));
    const { rootUri, ui, inputBox } = await api.openRepository(uri(args));
    return [api.state, api.repositories.length, rootUri.fsPath, ui.selected, inputBox.value, typeof api.git.path];
  }, w.root);
  assert.deepEqual(opened, ['initialized', 1, w.root, true, '', 'string']);
  const clean = await all();
  const head = w.git('rev-parse', 'HEAD');
  assert.deepEqual([clean.name, clean.commit, clean.kind, clean.refs, clean.same], ['main', head, 'repository', [], true]);
  assert.deepEqual([clean.merge, clean.index, clean.work, clean.untracked, clean.remotes], [[], [], [], [], []]);

  w.write('test.js', 'staged');
  w.git('add', 'test.js');
  w.write('test.js', 'changed');
  w.git('mv', 'b.txt', 'c.txt');
  w.write('new.txt', '');
  w.updated();
  const changed = await w.run(async ({ kept, vscode }) => {
    if (!kept.repository.state.untrackedChanges.length && !kept.repository.state.workingTreeChanges.length) {
      await new Promise(resolve => kept.repository.state.onDidChange(resolve));
    }
  }).then(all);
  assert.deepEqual(changed.index.sort(), [['c.txt', 'b.txt', 'c.txt', 3], ['test.js', 'test.js', null, 0]]);
  assert.deepEqual(changed.work.sort(), [['new.txt', 'new.txt', null, 7], ['test.js', 'test.js', null, 5]]);
  assert.ok(changed.changes >= 1 && changed.same);

  // Two sides of one file, and a remote that has other commits.
  w.git('reset', '-q', '--hard');
  w.git('checkout', '-qb', 'other');
  w.write('conflict', 'theirs\n');
  await w.commit('theirs');
  w.git('checkout', '-q', 'main');
  w.write('conflict', 'ours\n');
  await w.commit('ours');
  const place = w.root.replaceAll('\\', '/');
  w.git('remote', 'add', 'origin', place);
  w.git('fetch', '-q', 'origin');
  w.git('branch', '-q', '--set-upstream-to', 'origin/other');
  const merged = await w.run(({ kept }) => kept.repository.merge('other').catch(error => error.gitErrorCode));
  assert.equal(merged, 'Conflict');
  const conflict = await all();
  assert.deepEqual(conflict.merge, [['conflict', 'conflict', null, 18]]);
  assert.deepEqual([conflict.apart, conflict.upstream.remote, conflict.upstream.name], [[1, 1], 'origin', 'other']);
  assert.deepEqual(conflict.remotes, [{ name: 'origin', fetchUrl: place, pushUrl: place, isReadOnly: false }]);
  await w.run(({ kept }) => kept.repository.mergeAbort());
  assert.deepEqual((await all()).merge, []);
  assert.equal(await w.run(({ kept }) => kept.repository.rebase('other').catch(error => error.gitErrorCode)), 'Conflict');
  assert.equal((await all()).rebase, 'ours');
  w.write('conflict', 'both\n');
  assert.equal(await w.run(({ kept }) => kept.repository.commit('', { all: true })), null);
  assert.equal(w.git('log', '--format=%s'), 'ours\ntheirs\nbase');
  assert.equal((await all()).rebase, undefined);
  await w.h.stop();
});

test('extensions commit, branch, stash, compare and undo with the usual errors', async t => {
  const w = await gitWindow(t);
  await w.commit();
  const events = await w.run(async ({ api, kept, uri, args }) => {
    const repository = kept.repository = await api.openRepository(uri(args));
    kept.events = [];
    repository.onDidCommit(() => kept.events.push('commit'));
    repository.onDidCheckout(() => kept.events.push('checkout'));
    repository.inputBox.value = 'A text';
    return kept.events;
  }, w.root);
  assert.deepEqual(events, []);
  assert.equal(w.seen.messages[w.root], 'A text');

  w.write('test.js', 'one\ntwo\n');
  w.write('new.txt', 'new\n');
  const files = ['test.js', 'new.txt'].map(name => join(w.root, name));
  const texts = await w.run(async ({ kept: { repository: r }, args: [file] }) => [
    await r.diffWithHEAD(file), (await r.diffWithHEAD()).map(change => change.status), await r.show('HEAD', file),
    (await r.buffer('HEAD', file)).toString(), (await r.getObjectDetails('HEAD', file)).size,
  ], files);
  assert.match(texts[0], /^diff --git a\/test\.js b\/test\.js[^]*\n-source/);
  assert.deepEqual(texts.slice(1), [[5], 'source', 'source', 6]);
  const committed = await w.run(async ({ kept, args: [file, added] }) => {
    const { repository: r } = kept;
    await r.add([file]);
    const staged = r.state.indexChanges.length;
    await r.revert([file]);
    const reverted = r.state.indexChanges.length;
    await r.commit('A text', { all: true });
    return [staged, reverted, r.state.workingTreeChanges.length, kept.events, (await r.getCommit('HEAD')).message,
      (await r.log({ maxEntries: 5, path: added })).length, await r.blame(file).then(text => text.includes('two'))];
  }, files);
  assert.deepEqual(committed, [1, 0, 0, ['commit'], 'A text', 1, true]);
  assert.equal(w.seen.messages[w.root], 'template');
  assert.equal(w.git('status', '--porcelain'), '');

  const branches = await w.run(async ({ kept }) => {
    const { repository: r } = kept, code = error => error.gitErrorCode;
    await r.createBranch('topic', true);
    await r.setConfig('branch.topic.description', 'About');
    await r.tag('v1', 'First');
    const names = (await r.getRefs({})).map(ref => ref.name);
    return [r.state.HEAD.name, names, await r.getConfig('branch.topic.description'), await r.createBranch('a..b', false).catch(code),
      (await r.getBranchBase('topic'))?.name, (await r.getBranches({})).length,
      await r.generateRandomBranchName(), kept.events, await r.commit('Nothing').catch(error => error.message)];
  });
  assert.deepEqual(branches, ['topic', ['main', 'topic', 'v1'], 'About', 'InvalidBranchName', null, 2, 'quick-fox', ['commit', 'commit'], 'Failed to execute git']);

  w.write('test.js', 'later\n');
  w.write('new.txt', 'later\n');
  const stashed = await w.run(async ({ kept: { repository: r }, args: [file, added] }) => {
    await r.createStash({ message: 'Later' });
    const clean = r.state.workingTreeChanges.length;
    await r.popStash();
    const back = r.state.workingTreeChanges.length;
    await r.clean([file]);
    await r.restore([added]);
    return [clean, back, r.state.workingTreeChanges.length];
  }, files);
  assert.deepEqual(stashed, [0, 2, 0]);

  // New files go to the Trash, or the user says what happens.
  const extra = join(w.root, 'extra.txt');
  writeFileSync(extra, '');
  await w.run(({ kept: { repository: r }, args }) => r.status().then(() => r.clean([args])), extra);
  assert.deepEqual([w.seen.trashed, existsSync(extra)], [[extra], false]);
  w.write('.gitignore', '*.log\n!keep.log\n');
  const ignored = await w.run(async ({ kept: { repository: r }, args }) => [...await r.checkIgnore(args)],
    ['a.log', 'keep.log', 'a.txt', '../b.log'].map(name => join(w.root, name)));
  assert.deepEqual(ignored, [join(w.root, 'a.log')]);
  await w.h.stop();
});

test('extensions read files of a commit and of the index', async t => {
  const w = await gitWindow(t);
  await w.commit();
  const first = w.git('rev-parse', 'HEAD');
  w.write('test.js', 'staged');
  const module = join(w.dir, 'module');
  mkdirSync(module);
  w.gitIn(module, 'init', '-q');
  w.gitIn(module, 'commit', '-q', '--allow-empty', '-m', 'inside');
  w.git('submodule', 'add', '-q', module.replaceAll('\\', '/'), 'lib');
  w.git('commit', '-q', '-m', 'module');
  await w.run(({ api, uri, args }) => api.openRepository(uri(args)), w.root);
  const read = (name, ...refs) => w.run(async ({ api, uri, vscode, args: [path, refs] }) => {
    const texts = [];
    for (const ref of refs) {
      const address = api.toGitUri(uri(path), ref);
      texts.push(await vscode.workspace.fs.readFile(address).then(bytes => new TextDecoder().decode(bytes), error => error.code));
    }
    return texts;
  }, [join(w.root, name), refs]);
  const empty = '4b825dc642cb6eb9a060e54bf8d69288fbee4904';
  // Without a change in the index, "~" is the last commit.
  assert.deepEqual(await read('test.js', 'HEAD', first, '', '~', empty, 'nothing'), ['source', 'source', 'source', 'source', '', 'FileNotFound']);
  assert.deepEqual(await read('lib', 'HEAD', first), [`Subproject commit ${w.gitIn(module, 'rev-parse', 'HEAD')}\n`, 'FileNotFound']);

  const shown = await w.run(async ({ api, kept, uri, vscode, args }) => {
    const address = api.toGitUri(uri(args), '~');
    const { type, size } = await vscode.workspace.fs.stat(address);
    const doc = kept.doc = await vscode.workspace.openTextDocument(address);
    const written = await vscode.workspace.fs.writeFile(address, new Uint8Array()).catch(error => error.code);
    return [type, size, doc.getText(), doc.languageId, written];
  }, join(w.root, 'test.js'));
  assert.deepEqual(shown, [1, 6, 'source', 'javascript', 'NoPermissions']);
  const staged = await w.run(async ({ api, kept, vscode, args }) => {
    const changed = new Promise(resolve => vscode.workspace.onDidChangeTextDocument(({ document, contentChanges }) => {
      if (document === kept.doc && contentChanges.length) resolve();
    }));
    await api.repositories[0].add([args]);
    await changed;
    return kept.doc.getText();
  }, join(w.root, 'test.js'));
  assert.equal(staged, 'staged');
  assert.deepEqual(await read('test.js', 'HEAD', '', '~'), ['source', 'staged', 'staged']);
  const opened = w.run(async ({ api, uri, vscode, args }) => {
    await vscode.commands.executeCommand('vscode.diff', api.toGitUri(uri(args), 'HEAD'), uri(args), 'Changes');
    return 'open';
  }, join(w.root, 'test.js'));
  const diff = await w.h.next('diff');
  assert.deepEqual([diff.before, diff.after, diff.title], ['source', 'staged', 'Changes']);
  w.h.result(diff, true);
  assert.equal(await opened, 'open');
  await w.h.stop();
});

test('fetch, pull and push reach a remote, and worktrees get a free folder', async t => {
  const w = await gitWindow(t);
  await w.commit();
  const other = join(w.dir, 'other'), remote = join(w.dir, 'remote.git');
  w.git('clone', '-q', '--bare', '.', remote);
  w.gitIn(w.dir, 'clone', '-q', remote, other);
  const pushed = await w.run(async ({ api, kept, uri, args: [root, remote] }) => {
    const r = kept.repository = await api.openRepository(uri(root));
    await r.addRemote('origin', remote);
    await r.fetch();
    await r.setBranchUpstream('main', 'origin/main');
    await r.createBranch('topic', true);
    await r.push('origin', 'topic', true);
    return [r.state.HEAD.upstream, r.state.remotes.length, (await r.getRemoteRefs('origin', { heads: true })).map(ref => ref.name)];
  }, [w.root, remote]);
  assert.deepEqual(pushed, [{ remote: 'origin', name: 'topic', commit: w.git('rev-parse', 'HEAD') }, 1, ['main', 'topic']]);

  writeFileSync(join(other, 'test.js'), 'theirs');
  w.gitIn(other, 'commit', '-qam', 'theirs');
  w.gitIn(other, 'push', '-q');
  const pulled = await w.run(async ({ kept: { repository: r } }) => {
    await r.checkout('main');
    await r.fetch({ remote: 'origin', prune: true });
    const { behind } = r.state.HEAD;
    await r.pull();
    return [behind, r.state.HEAD.behind];
  });
  assert.deepEqual([pulled, w.read('test.js')], [[1, 0], 'theirs']);
  writeFileSync(join(other, 'test.js'), 'again');
  w.gitIn(other, 'commit', '-qam', 'again');
  w.gitIn(other, 'push', '-q');
  w.write('test.js', 'mine');
  await w.commit('mine');
  assert.equal(await w.run(({ kept: { repository: r } }) => r.push().catch(error => error.gitErrorCode)), 'PushRejected');

  const worktrees = await w.run(async ({ kept: { repository: r } }) => {
    const one = await r.createWorktree({ branch: 'feature/a' });
    const again = await r.createWorktree({ path: one, commitish: 'main', branch: 'b' });
    const count = r.state.worktrees.length;
    await r.deleteWorktree(again);
    return [one, again, count, r.state.worktrees.length];
  });
  const place = join(w.dir, 'project.worktrees', 'feature-a');
  assert.deepEqual(worktrees.slice(0, 2).map(fsPath), [place, place + '-1']);
  assert.equal(worktrees[2] - worktrees[3], 1);
  assert.ok(existsSync(place) && !existsSync(place + '-1'));
  assert.deepEqual(w.seen.worktrees, [[w.root, place], [w.root, place + '-1']]);
  await w.h.stop();
});

test('new repositories, clones and the commands of the API', async t => {
  const w = await gitWindow(t);
  await w.commit();
  const [folder, parent, plain] = ['new', 'clones', 'plain'].map(name => join(w.dir, name));
  for (const path of [folder, parent, plain]) mkdirSync(path);
  const made = await w.run(async ({ api, uri, args: [root, folder, parent, plain] }) => {
    const opened = [];
    await api.openRepository(uri(root));
    api.onDidOpenRepository(repository => opened.push(repository.rootUri.fsPath));
    const created = await api.init(uri(folder), { defaultBranch: 'trunk' });
    const copy = await api.clone(uri(root), { parentPath: uri(parent), postCloneAction: 'none' });
    return [created?.state.HEAD?.name, opened, copy?.fsPath, await api.openRepository(uri(plain)), await api.getRepositoryRoot(uri(plain)),
      (await api.getRepositoryRoot(copy)).fsPath, api.getRepository(uri(copy.fsPath + '/test.js'))];
  }, [w.root, folder, parent, plain]);
  const copy = join(parent, 'project');
  assert.deepEqual(made.slice(0, 2), ['trunk', [folder]]);
  assert.deepEqual([made[2], made[5]].map(fsPath), [copy, copy]);
  assert.deepEqual([made[3], made[4], made[6]], [null, null, null]);
  assert.equal(readFileSync(join(copy, 'test.js'), 'utf8'), 'source');

  const commands = await w.run(async ({ vscode, args }) => {
    const run = (name, ...rest) => vscode.commands.executeCommand('git.api.' + name, ...rest);
    const { HEAD, workingTreeChanges } = await run('getRepositoryState', args);
    return [await run('getRepositories'), HEAD.type, workingTreeChanges, await run('getRepositoryState', 'file:///missing')];
  }, fileUri(w.root));
  assert.deepEqual(commands, [[fileUri(w.root), fileUri(folder)], 'Head', [], null]);

  // The window can close a repository too.
  w.seen.roots.pop();
  w.updated();
  const closed = await w.run(async ({ api }) => {
    if (api.repositories.length > 1) await new Promise(resolve => api.onDidCloseRepository(resolve));
    return api.repositories.length;
  });
  assert.equal(closed, 1);
  assert.match(await w.run(({ git }) => { try { git.getAPI(2); } catch (error) { return error.message; } }), /^No API version 2 found/);
  await w.h.stop();
});

test('other extensions add logins, rules, commands and ways to publish', async t => {
  const w = await gitWindow(t, { settings: { branchProtection: ['release/*'] } });
  await w.commit();
  w.git('remote', 'add', 'origin', 'https://example.invalid/a');
  w.git('update-ref', 'refs/remotes/origin/main', 'HEAD');
  w.git('branch', '-q', '--set-upstream-to', 'origin/main');
  const protectedNow = await w.run(async ({ api, vscode, uri, args, kept }) => {
    const r = kept.repository = await api.openRepository(uri(args));
    Object.assign(kept, { calls: [], disposables: [
      api.registerCredentialsProvider({ async getCredentials(uri) {
        kept.calls.push(uri.toString());
        return uri.authority === 'example.invalid' ? { username: 'me', password: 'secret' } : undefined;
      } }),
      api.registerPushErrorHandler({ async handlePushError(repository, remote, refspec, error) {
        kept.calls.push([repository === r, remote.name, refspec, error.gitErrorCode]);
        return refspec === 'main:main';
      } }),
      api.registerPostCommitCommandsProvider({ getCommands: () => [{ command: 'fixture.after', title: 'Commit & Tell' }] }),
      api.registerBranchProtectionProvider(uri(args), {
        onDidChangeBranchProtection: new vscode.EventEmitter().event,
        provideBranchProtection: () => [{ remote: 'origin', rules: [{ include: ['ma*'] }, { exclude: ['main', 'topic'] }] }],
      }),
      api.registerRemoteSourceProvider({
        name: 'Somewhere', icon: 'github', getRemoteSources: () => [{ name: 'tool', url: 'https://example.invalid/tool' }],
        async publishRepository(repository) { await repository.addRemote('new', 'https://example.invalid/new'); },
      }),
      vscode.commands.registerCommand('fixture.after', repository => kept.calls.push(['after', repository === r])),
    ] });
    api.onDidPublish(({ repository, branch }) => kept.calls.push(['published', repository === r, branch]));
    return [r.isBranchProtected(), ...['release/1', 'topic', 'other'].map(name => r.isBranchProtected({ name })),
      ...['topic', 'other'].map(name => r.isBranchProtected({ name, upstream: { remote: 'origin', name } }))];
  }, w.root);
  assert.deepEqual(protectedNow, [true, true, false, false, false, true]);
  const offer = w.seen.offers.at(-1);
  assert.deepEqual([offer.sources, offer.credentials, offer.pushErrors, offer.publishers],
    [true, true, true, [{ name: 'Somewhere', icon: 'github' }]]);
  assert.deepEqual(offer.repositories, [{
    root: w.root, after: [{ command: 'fixture.after', title: 'Commit & Tell' }],
    protection: [{ remote: 'origin', rules: [{ include: ['ma*'], exclude: [] }, { include: [], exclude: ['main', 'topic'] }] }],
  }]);

  // What the card of a commit shows comes from the first one that knows it.
  await w.run(({ api, kept, vscode, uri, args }) => {
    const add = provider => kept.disposables.push(api.registerSourceControlHistoryItemDetailsProvider(provider));
    kept.asked = [];
    add({ provideAvatar() { throw new Error('No account'); }, provideHoverCommands: () => undefined, provideMessageLinks: async () => undefined });
    add({
      async provideAvatar(repository, query) {
        kept.asked.push([repository === kept.repository, query]);
        return new Map(query.commits.map(({ hash, authorEmail }) => [hash, authorEmail && 'https://example.invalid/' + authorEmail]));
      },
      provideHoverCommands: () => [{ title: '$(github) Open It', tooltip: 'On the web', command: 'fixture.open', arguments: [uri(args)] }, { title: 'No command' }],
      provideMessageLinks: async (repository, message) => message.replace('#1', '[#1](https://example.invalid/1)'),
    });
  }, w.root);
  assert.deepEqual([w.seen.offers.at(-1).details, offer.details], [true, false]);
  const commits = [{ hash: 'a1', authorName: 'Ada', authorEmail: 'ada' }, { hash: 'b2', authorName: 'Bo' }];
  const { commands: [open, ...others], ...details } = await w.ask('commitDetails', { root: w.root, hash: 'a1', message: 'Fix #1' });
  assert.deepEqual(details, { message: 'Fix [#1](https://example.invalid/1)' });
  assert.deepEqual([open.command, open.text, open.iconId, open.tooltip, others], ['fixture.open', 'Open It', 'github', 'On the web', []]);
  assert.deepEqual([open.arguments[0].scheme, open.arguments[1]], ['file', 'a1']);
  assert.deepEqual(await w.ask('avatars', { root: w.root, commits }), { a1: 'https://example.invalid/ada' });
  assert.deepEqual(await w.run(({ kept }) => kept.asked), [[true, { commits, size: 20 }]]);
  const dot = 'iVBORw0KGgo=';
  assert.equal(await w.ask('picture', { address: 'data:image/png;base64,' + dot }), dot);
  for (const address of ['http://example.invalid/a.png', 'file:///a.png', 'nothing']) assert.equal(await w.ask('picture', { address }), null);

  assert.deepEqual(await w.ask('credentials', { address: 'https://example.invalid' }), { username: 'me', password: 'secret' });
  assert.equal(await w.ask('credentials', { address: 'https://other.invalid' }), null);
  const failed = target => w.ask('pushFailed', { root: w.root, remote: 'origin', target, stdout: '', stderr: 'error: failed to push some refs to x' });
  assert.deepEqual([await failed('main:main'), await failed('main:other')], [true, false]);
  await w.ask('afterCommit', { root: w.root, command: 'fixture.after' });
  assert.equal(await w.ask('publish', { root: w.root, publisher: 0 }), true);
  w.updated({ root: w.root, published: 'topic' });
  const calls = await w.run(async ({ kept }) => {
    for (let count = 0; count < 100 && kept.calls.length < 7; count++) await new Promise(resolve => setTimeout(resolve, 50));
    return kept.calls;
  });
  assert.deepEqual(calls, ['https://example.invalid/', 'https://other.invalid/', [true, 'origin', 'main:main', 'PushRejected'],
    [true, 'origin', 'main:other', 'PushRejected'], ['after', true], ['published', true, 'main'], ['published', true, 'topic']]);
  assert.match(w.git('remote'), /new/);

  const picked = w.ask('pickSource', {});
  const pick = await w.h.next('pick');
  assert.deepEqual(pick.items.map(item => item.label), ['Clone from Somewhere']);
  w.h.send({ type: 'quickInput', ...pick.options.live, action: 'hide' });
  assert.equal(await picked, null);
  await w.run(({ kept }) => kept.disposables.forEach(one => one.dispose()));
  assert.deepEqual([w.seen.offers.at(-1).sources, w.seen.offers.at(-1).publishers, w.seen.offers.at(-1).details], [false, [], false]);
  await w.h.stop();
});
