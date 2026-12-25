// Git on another computer: what the window asks, and what our extension over
// there does.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { createNames } from '../src/git/there/names.mjs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { buildServer } from '../build-server.mjs';
import { launch, project } from './helpers.mjs';

const server = await buildServer();
const { commit, version } = JSON.parse(readFileSync(join(server, 'product.json')));
const remote = resolve(import.meta.dirname, 'remote-fixture');
/** A path as the window names it. */
const named = path => pathToFileURL(path).pathname.split('/').map(decodeURIComponent).join('/');
const env = { GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: '/dev/null', LC_ALL: 'C', GIT_AUTHOR_NAME: 'A', GIT_AUTHOR_EMAIL: 'a@example.invalid',
  GIT_COMMITTER_NAME: 'A', GIT_COMMITTER_EMAIL: 'a@example.invalid' };

async function start(t, { authority = 'test+box', granted = true, own = {}, settings } = {}) {
  const p = project(t);
  const there = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-')));
  const files = join(there, 'files');
  if (settings) {
    mkdirSync(join(there, 'server/data/Machine'), { recursive: true });
    writeFileSync(join(there, 'server/data/Machine/settings.json'), JSON.stringify(settings));
  }
  const mode = { support: {}, inside: [], remote: authority, granted, far: { first: 1, extensions: [] },
    folder: { uri: `vscode-remote://${encodeURIComponent(authority)}` + pathToFileURL(files).pathname, name: 'files' } };
  p.env = { CODE_GPUI_RESTRICTED: JSON.stringify(mode), CODE_GPUI_WORKSPACE_FOLDERS: '[]', CODE_GPUI_TEST_SERVER: server, CODE_GPUI_TEST_THERE: there, ...own };
  const hosts = p.hosts = [];
  t.after(async () => {
    for (const stop of hosts) await stop();
    rmSync(there, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  });
  const h = await launch(t, p, remote);
  h.send({ type: 'resolveAuthority', authority, attempt: 1 });
  await h.next('authority');
  h.send({ type: 'there', version, commit });
  const said = [];
  let count = 0;
  /** The next message that fits. */
  async function hear(fits) {
    for (;;) {
      const at = said.findIndex(fits);
      if (at >= 0) return said.splice(at, 1)[0];
      const { messages, gone } = await h.next('gitThere');
      assert.equal(gone, undefined);
      said.push(...messages);
    }
  }
  const post = (...messages) => h.send({ type: 'gitThere', messages });
  const folder = named(files);
  /** Everything that a run says, up to its end. */
  async function end(id) {
    const all = { out: '', err: '', parts: 0 };
    for (;;) {
      const { out = '', err = '', ...rest } = await hear(message => message.id === id);
      all.out += Buffer.from(out, 'base64'), all.err += Buffer.from(err, 'base64'), all.parts++;
      if (rest.end || rest.failed || rest.skipped) return { ...all, ...rest };
    }
  }
  const run = (args, more) => {
    const id = ++count;
    post({ op: 'run', id, cwd: folder, args, env, ...more });
    return end(id);
  };
  const ask = async (...files) => {
    const id = ++count;
    post({ op: 'files', id, files });
    return (await hear(message => message.id === id)).files;
  };
  return { h, there, files, folder, hear, post, run, end, ask, next: () => ++count };
}

test('Git runs next to the folder and says all it has to say', async t => {
  const { h, there, files, folder, hear, post, run, end, next } = await start(t);
  const { ready } = await hear(message => message.ready);
  assert.equal(ready.system, process.platform);
  assert.match(ready.git.version, /^\d+\.\d+/);
  assert.equal(existsSync(ready.git.path), true);

  assert.equal((await run(['init', '-q', '-b', 'main'])).code, 0);
  assert.equal((await run(['rev-parse', '--show-toplevel'])).out.trim(), files.replaceAll('\\', '/'));
  // An absolute path keeps what stands before it.
  const text = '😀 many words\n'.repeat(120_000);
  writeFileSync(join(files, 'large.txt'), text);
  await run(['add', { path: folder + '/large.txt' }]);
  assert.equal((await run(['commit', '-q', '-F', '-'], { input: Buffer.from('Größe\n').toString('base64') })).code, 0);
  assert.equal((await run(['log', '--format=%s'])).out, 'Größe\n');
  const shown = await run(['cat-file', 'blob', 'HEAD:large.txt']);
  assert.ok(shown.out === text && shown.parts > 1, String(shown.parts));
  const cut = await run(['cat-file', 'blob', 'HEAD:large.txt'], { most: 1000 });
  assert.equal(cut.over, true);
  const wrong = await run(['cat-file', 'blob', 'HEAD:missing']);
  assert.equal(wrong.code, 128);
  assert.match(wrong.err, /^fatal: /);
  assert.equal((await run(['status'], { cwd: folder + '/missing' })).failed.code, 'ENOENT');

  // Nothing leads Git to another repository but the window itself.
  assert.equal((await run(['rev-parse', '--git-dir'], { env: { ...env, GIT_DIR: null } })).out.trim(), '.git');

  // One that depends on the answer of another only runs if that is as expected.
  const [one, two, three] = [next(), next(), next()];
  const hash = createHash('sha256').update('main\n').digest('hex');
  const branch = { op: 'run', cwd: folder, env };
  post({ ...branch, id: one, args: ['branch', '--show-current'] },
    { ...branch, id: two, args: ['tag'], after: { id: one, hash } }, { ...branch, id: three, args: ['tag'], after: { id: one, hash: 'other' } });
  assert.deepEqual([(await end(one)).out, (await end(two)).code, (await end(three)).skipped], ['main\n', 0, true]);

  // A second window finds the copy of the extension.
  const place = join(there, 'server/data/User/globalStorage/code-gpui.git-there');
  assert.equal(readdirSync(place).length, 1);
  assert.match(readdirSync(place)[0], /^[0-9a-f]{16}$/);
  await h.stop();
});

test('a new way to the other computer takes over at once', async t => {
  const authority = 'test+managed', { h, hear, run } = await start(t, { authority });
  await hear(message => message.ready);
  assert.equal((await run(['--version'])).code, 0);
  // The window asks for the way again, and VS Code drops what used the old one.
  h.send({ type: 'resolveAuthority', authority, attempt: 1 });
  await h.next('authority');
  const time = Date.now();
  assert.equal((await run(['--version'])).code, 0);
  assert.ok(Date.now() - time < 10000);
  await h.stop();
});

test('somebody can stop a run', async t => {
  const { h, hear, post, run, end, next } = await start(t);
  await hear(message => message.ready);
  await run(['init', '-q']);
  const id = next();
  // It waits for a text that never comes to an end.
  post({ op: 'run', id, cwd: named(process.cwd()), args: ['-c', `alias.wait=!"${process.execPath.replaceAll('\\', '/')}" -e "setInterval(() => {}, 1000); console.log(1)"`, 'wait'], env, live: true });
  setTimeout(() => post({ op: 'stop', id }), 700);
  const { code } = await end(id);
  assert.notEqual(code, 0);
  assert.equal((await run(['--version'])).code, 0);
  await h.stop();
});

test('real paths get the names that the window knows', async t => {
  const base = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-')));
  t.after(() => rmSync(base, { recursive: true, force: true }));
  const at = (...parts) => join(base, ...parts).replace(/^[A-Z]:/, drive => drive.toLowerCase());
  mkdirSync(at('data/home/me/work/inner'), { recursive: true });
  symlinkSync(at('data/home'), at('home'), 'junction');
  symlinkSync(at('data/home/me/work'), at('other'), 'junction');
  let names = await createNames([at('home/me/work')]);
  assert.equal(names(at('data/home/me/work/inner')), at('home/me/work/inner'));
  assert.equal(names(at('data/home/me')), at('home/me'));
  assert.equal(names(at('data/home')), at('home'));
  assert.equal(names(at('data/homes')), at('data/homes'));
  names = await createNames([at('other'), at('missing')]);
  assert.equal(names(at('data/home/me/work/inner')), at('other/inner'));
  assert.equal(names(at('data/home/me')), at('data/home/me'));
  names = await createNames([at('data/home/me/work')]);
  assert.equal(names(at('home')), at('home'));
});

test('files of a repository can be read and changed', async t => {
  const { h, files, folder, hear, ask } = await start(t);
  await hear(message => message.ready);
  const at = name => folder + '/' + name;
  const data = text => Buffer.from(text).toString('base64');
  mkdirSync(join(files, 'real'));
  const [real, facts, missing, list] = await ask({ do: 'real', path: folder + '/real/../side.txt' }, { do: 'lstat', path: at('side.txt') },
    { do: 'read', path: at('none') }, { do: 'list', path: folder });
  assert.equal(real.value.toLowerCase(), at('side.txt').toLowerCase());
  assert.deepEqual([facts.value.kind, facts.value.size], ['file', 6]);
  assert.equal(missing.error.code, 'ENOENT');
  assert.deepEqual(list.value.sort(), [['real', 'folder'], ['side.txt', 'file']]);
  const [read] = await ask({ do: 'read', path: at('side.txt'), most: 3 });
  assert.equal(Buffer.from(read.value.data, 'base64').toString(), 'the');

  const [kept] = await ask({ do: 'beside', path: at('side.txt'), data: data('later') });
  assert.equal(readdirSync(files).length, 3);
  const [placed] = await ask({ do: 'rename', path: kept.value.path, to: at('new.txt') });
  assert.equal(placed.error, undefined);
  assert.equal(readFileSync(join(files, 'new.txt'), 'utf8'), 'later');
  const [aside] = await ask({ do: 'aside', path: at('new.txt') });
  assert.equal(existsSync(join(files, 'new.txt')), false);
  assert.equal((await ask({ do: 'rename', path: aside.value.path, to: at('side.txt') }))[0].error.code, 'EEXIST');
  await ask({ do: 'remove', path: aside.value.path });
  assert.deepEqual(readdirSync(files).sort(), ['real', 'side.txt']);

  const done = await ask({ do: 'mkdir', path: at('a/b') }, { do: 'write', path: at('a/b/one'), data: data('one'), fresh: true },
    { do: 'write', path: at('a/b/one'), data: data('two') },
    { do: 'copy', path: at('a/b/one'), to: at('a/copy') }, { do: 'rename', path: at('a/copy'), to: at('a/moved') });
  assert.ok(done.every(answer => !answer.error), JSON.stringify(done));
  assert.equal(readFileSync(join(files, 'a/moved'), 'utf8'), 'two');
  // After an error nothing goes on.
  const half = await ask({ do: 'rename', path: at('a/moved'), to: at('a/b/one') }, { do: 'remove', path: at('a/b/one') });
  assert.deepEqual(half.map(answer => answer.error.code), ['EEXIST']);
  await ask({ do: 'removeAll', path: at('a') });
  assert.equal(existsSync(join(files, 'a')), false);
  await h.stop();
});

test('passwords and messages come from the window', async t => {
  const { h, files, folder, hear, post, run, end, next } = await start(t);
  await hear(message => message.ready);
  await run(['init', '-q', '-b', 'main']);
  writeFileSync(join(files, 'a.txt'), 'a');
  await run(['add', 'a.txt']);
  const id = next();
  post({ op: 'run', id, cwd: folder, args: ['commit'], env: { ...env, GIT_EDITOR: '?' } });
  const edit = await hear(message => message.ask);
  assert.deepEqual([edit.run, edit.kind, edit.text.toLowerCase()], [id, 'edit', (folder + '/.git/COMMIT_EDITMSG').toLowerCase()]);
  writeFileSync(join(files, '.git/COMMIT_EDITMSG'), 'From the window\n');
  post({ op: 'answer', ask: edit.ask, text: '' });
  assert.equal((await end(id)).code, 0);
  assert.equal((await run(['log', '--format=%s'])).out, 'From the window\n');

  const login = { ...env, GIT_ASKPASS: '?', SSH_ASKPASS: '?' };
  const fill = more => ({ op: 'run', cwd: folder, args: ['-c', 'credential.helper=', 'credential', 'fill'], env: login,
    input: Buffer.from('protocol=https\nhost=example.invalid\n\n').toString('base64'), ...more });
  const two = next();
  post(fill({ id: two }));
  const user = await hear(message => message.ask);
  assert.deepEqual([user.kind, user.text], ['https', "Username for 'https://example.invalid':"]);
  post({ op: 'answer', ask: user.ask, text: 'me' });
  const password = await hear(message => message.ask);
  assert.match(password.text, /^Password for/);
  post({ op: 'answer', ask: password.ask, text: 'sécret word' });
  assert.match((await end(two)).out, /username=me\npassword=sécret word\n/);

  // Nobody wants to answer.
  const three = next();
  post(fill({ id: three }));
  post({ op: 'answer', ask: (await hear(message => message.ask)).ask });
  assert.equal((await end(three)).code, 128);
  // Git ends, and its question goes, too.
  const four = next();
  post(fill({ id: four }));
  const { ask } = await hear(message => message.ask);
  post({ op: 'stop', id: four });
  assert.deepEqual(await hear(message => message.gone), { gone: ask });
  await end(four);
  await h.stop();
});

test('the settings over there choose Git, and only there', async t => {
  const { h, hear, run } = await start(t, { settings: { 'git.path': [join(tmpdir(), 'no-such-git'), process.execPath] } });
  // Node is no Git, so the usual one runs.
  const { ready } = await hear(message => message.ready);
  assert.notEqual(ready.git.path, process.execPath);
  assert.equal((await run(['--version'])).code, 0);
  await h.stop();
});

test('nothing starts without trust, and no extension finds the runner', async t => {
  const { h, there } = await start(t, { granted: false });
  h.command('_codeGpui.git.send');
  assert.match((await h.next('error')).text, /not found/);
  assert.equal(existsSync(join(there, 'server/data/User/globalStorage/code-gpui.git-there')), false);
  assert.ok(!h.pendingTypes().includes('gitThere'));
  await h.stop(/.*not found.*/g);
});
