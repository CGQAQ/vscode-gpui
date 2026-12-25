// The API of VS Code's Git extension for extensions on another computer. The
// window is played here: it runs what may ask for something, over there.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { env, start } from './git-there.mjs';

const fixture = resolve(import.meta.dirname, 'git-api-fixture'), base = resolve(import.meta.dirname, '../dist/extensions/git-base');
const config = '[user]\n\tname = There\n\temail = there@example.invalid\n[core]\n\tautocrlf = false\n[commit]\n\tgpgSign = false\n';

/** The place in an address of the window. */
const at = address => decodeURIComponent(new URL(address).pathname).replace(/^\/[A-Z]:/, drive => drive.toLowerCase());

/** `w.run` runs a function in an extension over there. */
async function open(t, options) {
  const seen = { calls: [], answers: new Map(), message: '', offers: [], opened: [] };
  let w, wake, ready = new Promise(resolve => { wake = resolve; }), count = 0;
  const runs = new Map();
  const git = (...args) => execFileSync('git', args, { cwd: w.files, env: { ...process.env, ...env }, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
  const kinds = {
    // The window has its own way to the same Git.
    run: ({ cwd, args, env: more, input }) => new Promise(resolve => {
      const id = 1000 + ++count, out = [], err = [];
      runs.set(id, ({ out: o, err: e, end, code, failed }) => {
        if (o) out.push(Buffer.from(o, 'base64'));
        if (e) err.push(Buffer.from(e, 'base64'));
        if (!end && !failed) return;
        runs.delete(id);
        resolve(failed ? undefined : { code, stdout: Buffer.concat(out).toString('base64'), stderr: Buffer.concat(err).toString('base64') });
      });
      w.post({ op: 'run', id, cwd: at(cwd), args, env: { ...env, ...more }, input });
    }),
    branchName: () => 'quick-fox',
    message({ text }) { seen.message = text ?? 'template'; },
    worktreeCreated({ root, path }) { seen.worktree = [root, path]; },
    offer({ op, ...offer }) { seen.offers.push(offer); },
    answer({ id, value }) { seen.answers.get(id)(value); },
  };
  const rows = () => [{ root: w.address(w.files), selected: true, message: seen.message, revision: git('status', '--porcelain=v2', '--branch', '-uall') + git('for-each-ref') + git('config', '--list', '--local') }];
  async function answer(event) {
    await ready;
    const reply = value => w.h.result(event, value, value !== undefined);
    if (event.type === 'gitRepositories') return reply(rows());
    if (event.type === 'nativeCommand') {
      seen.opened.push([event.id, event.arg]);
      return reply(true);
    }
    seen.calls.push(event.call);
    const value = await kinds[event.call.op](event.call);
    if (event.requestId) reply(value);
  }
  w = await start(t, { ...options, files: { 'home/.gitconfig': config, 'files/a.txt': 'one\n' }, handle(event) {
    if (event.type === 'gitThere') {
      event.messages = event.messages?.filter(message => !runs.get(message.id)?.(message) && !(message.id > 1000));
      return event.messages?.length === 0;
    }
    if (!['git', 'gitRepositories'].includes(event.type) && !(event.type === 'nativeCommand' && event.id.startsWith('git.'))) return false;
    answer(event);
    return true;
  } });
  git('init', '-q', '-b', 'main');
  git('add', '--all');
  git('commit', '-qm', 'first');
  await w.hear(message => message.ready);
  wake();
  async function run(work, args) {
    w.h.send({ type: 'command', id: 'fixture.git.run', args: [String(work), args] });
    return w.h.message();
  }
  return { ...w, seen, git,
    run,
    /** Events only arrive while somebody waits for one. */
    async until(fits) {
      for (let tries = 0; !fits(); tries++) {
        assert.ok(tries < 200, String(fits));
        await run(() => new Promise(resolve => setTimeout(resolve, 20)));
      }
    } };
}

test('extensions over there use the API of Git', async t => {
  const w = await open(t, { extensions: [{ path: fixture }] });
  const state = await w.run(async ({ api, vscode, kept }) => {
    const [folder] = vscode.workspace.workspaceFolders;
    const repository = kept.repository = await api.openRepository(folder.uri);
    kept.changes = 0;
    repository.state.onDidChange(() => kept.changes++);
    kept.commits = 0;
    repository.onDidCommit(() => kept.commits++);
    return { count: api.repositories.length, scheme: repository.rootUri.scheme, same: repository.rootUri.fsPath === folder.uri.fsPath, name: repository.state.HEAD.name,
      path: process.getBuiltinModule('node:fs').existsSync(api.git.path), selected: repository.ui.selected, side: process.env.CODE_GPUI_SIDE };
  });
  assert.deepEqual(state, { count: 1, scheme: 'file', same: true, name: 'main', path: true, selected: true, side: 'there' });
  // Reading needs nobody.
  assert.deepEqual(w.seen.calls.filter(({ op }) => op === 'run'), []);

  // The window tells when files change.
  writeFileSync(join(w.files, 'a.txt'), 'two\n');
  writeFileSync(join(w.files, 'new.txt'), 'new\n');
  const news = w.run(async ({ kept: { repository: { state } } }) => {
    if (!state.workingTreeChanges.length) await new Promise(resolve => state.onDidChange(resolve));
    return state.workingTreeChanges.map(({ uri, status }) => [uri.path.split('/').pop(), status]).sort();
  });
  w.h.send({ type: 'gitUpdated' });
  assert.deepEqual(await news, [['a.txt', 5], ['new.txt', 7]]);
  assert.deepEqual(await w.run(async ({ kept: { repository }, vscode }) => {
    const [{ uri }] = vscode.workspace.workspaceFolders, file = vscode.Uri.joinPath(uri, 'a.txt');
    const { api } = { api: vscode.extensions.getExtension('vscode.git').exports.getAPI(1) };
    return [await repository.show('HEAD', file.fsPath), (await repository.diffWithHEAD(file.fsPath)).includes('+two'),
      (await vscode.workspace.openTextDocument(api.toGitUri(file, 'HEAD'))).getText()];
  }), ['one\n', true, 'one\n']);

  // What changes the repository goes through the window, which could be asked for a password.
  const done = await w.run(async ({ kept }) => {
    const { repository } = kept;
    repository.inputBox.value = 'A text';
    await repository.commit('second', { all: true });
    await repository.createBranch(await repository.generateRandomBranchName(), true);
    return [repository.state.HEAD.name, repository.state.workingTreeChanges.length, kept.commits, (await repository.log()).map(({ message }) => message)];
  });
  assert.deepEqual(done, ['quick-fox', 0, 1, ['second', 'first']]);
  assert.equal(w.git('log', '-1', '--format=%s'), 'second');
  const runs = w.seen.calls.filter(({ op }) => op === 'run');
  assert.ok(runs.some(({ args }) => args.includes('commit')) && runs.every(({ cwd }) => at(cwd) === at(w.address(w.files))), JSON.stringify(runs));
  assert.equal(w.seen.message, 'template');
  assert.equal(at(w.seen.calls.find(({ op, text }) => op === 'message' && text === 'A text').root), at(w.address(w.files)));

  // The window brings files to a new worktree, so it has to know about it.
  const tree = await w.run(async ({ kept: { repository } }) => (await repository.createWorktree({ branch: 'tree' })).toString());
  await w.until(() => w.seen.worktree);
  assert.deepEqual(w.seen.worktree.map(at), [at(w.address(w.files)), at(w.address(tree))]);
  assert.ok(w.seen.worktree.every(address => address.startsWith('vscode-remote:')), String(w.seen.worktree));

  // There is no Trash, so somebody has to agree.
  writeFileSync(join(w.files, 'later.txt'), 'later\n');
  w.h.send({ type: 'command', id: 'fixture.git.run', args: [String(async ({ kept: { repository }, vscode }) => {
    await repository.status();
    await repository.clean([vscode.Uri.joinPath(repository.rootUri, 'later.txt').fsPath]);
  })] });
  assert.match((await w.h.next('modalMessage')).text, /Do you want to permanently delete/);
  await w.h.stop();
});

test('extensions over there answer the window, and depend on Git', async t => {
  const own = join(mkdtempSync(join(tmpdir(), 'code-gpui-test-')), 'own');
  t.after(() => rmSync(join(own, '..'), { recursive: true, force: true, maxRetries: 10, retryDelay: 50 }));
  cpSync(fixture, own, { recursive: true });
  const manifest = join(own, 'package.json');
  writeFileSync(manifest, JSON.stringify({ ...JSON.parse(readFileSync(manifest)), extensionDependencies: ['vscode.git'] }));
  const w = await open(t, { extensions: [{ path: own }, { path: base, builtin: true }] });
  await w.run(({ api, kept, vscode: { EventEmitter, workspace } }) => {
    api.registerRemoteSourceProvider({ name: 'Box', getRemoteSources: () => [] });
    api.registerCredentialsProvider({ getCredentials: uri => ({ username: 'me', password: uri.authority }) });
    api.registerPushErrorHandler({ handlePushError: async (repository, { name }, target, error) => { kept.error = [repository.rootUri.scheme, name, target, error.gitErrorCode]; return true; } });
    api.registerBranchProtectionProvider(workspace.workspaceFolders[0].uri, { onDidChangeBranchProtection: new EventEmitter().event,
      provideBranchProtection: () => [{ remote: 'origin', rules: [{ include: ['main'] }] }] });
  });
  await w.run(async ({ api, kept, vscode: { workspace } }) => { kept.repository = await api.openRepository(workspace.workspaceFolders[0].uri); });
  await w.until(() => w.seen.offers.at(-1)?.repositories[0]?.protection.length);
  const offer = w.seen.offers.at(-1);
  assert.deepEqual([offer.sources, offer.credentials, offer.pushErrors, at(offer.repositories[0].root), offer.repositories[0].protection],
    [true, true, true, at(w.address(w.files)), [{ remote: 'origin', rules: [{ include: ['main'], exclude: [] }] }]]);
  const ask = async (id, what, question) => {
    let answer;
    w.seen.answers.set(id, value => { answer = { value }; });
    w.h.send({ type: 'gitAsk', id, what, ...question });
    await w.until(() => answer);
    return answer.value;
  };
  assert.deepEqual(await ask(1, 'credentials', { address: 'https://example.invalid' }), { username: 'me', password: 'example.invalid' });
  w.git('remote', 'add', 'origin', 'https://example.invalid/a.git');
  w.h.send({ type: 'gitUpdated' });
  await w.run(({ api: { repositories: [{ state }] } }) => state.remotes.length ? undefined : new Promise(resolve => state.onDidChange(resolve)));
  assert.equal(await ask(2, 'pushFailed', { root: w.address(w.files), remote: 'origin', target: 'main', stdout: '', stderr: 'error: failed to push some refs to x' }), true);
  assert.deepEqual(await w.run(({ kept }) => kept.error), ['file', 'origin', 'main', 'PushRejected']);
  // A folder that is there, and not one of this computer.
  await w.run(({ vscode, uri }) => vscode.commands.executeCommand('git.openRepository', uri('/somewhere')));
  assert.equal(w.seen.opened.at(-1)[1].scheme, 'vscode-remote');
  await w.h.stop();
});
