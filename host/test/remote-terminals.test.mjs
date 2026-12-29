// Terminals of another computer, with the real server of VS Code. Only their
// programs get pipes instead of a terminal of the system.
import assert from 'node:assert/strict';
import { mkdtempSync, realpathSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { buildServer } from '../build-server.mjs';
import fixture from './remote-fixture/server.cjs';
import { link } from './remote-link.mjs';

const server = await buildServer(), shell = join(import.meta.dirname, 'remote-fixture/shell.mjs');
const system = { win32: 'windows', darwin: 'osx' }[process.platform] ?? 'linux';

async function start(t) {
  const dir = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-')));
  const running = await fixture.startServer({ server, dir });
  const { host, port, token, files } = running, links = [];
  const open = async () => {
    const one = await link(() => ({ host, port, token }));
    links.push(one);
    await one.until('connected');
    return one;
  };
  t.after(async () => {
    for (const one of links) await one.end();
    await running.stop();
    rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  });
  const root = pathToFileURL(files).pathname;
  const order = { terminal: 1, columns: 90, rows: 20, root, name: 'files', shell: { path: process.execPath, args: [shell, 'one'] } };
  return { open, order, files };
}

test('a program runs on the other computer and answers', async t => {
  const { open, order, files } = await start(t);
  const c = await open(), said = c.terminal(1);
  // Another window hears nothing of it.
  const other = await open();
  // What people type before the program is there isn't lost.
  const opened = c.ask('open', '/', { ...order, secret: 'abc', shell: { ...order.shell, env: { OWN: 'mine', TELL_SIZE: '1' } },
    settings: { ['terminal.integrated.env.' + system]: { FROM_SETTINGS: 'yes', OWN: 'theirs' } },
    changes: [['a.b', [['OWN', { variable: 'OWN', value: '!', type: 2 }], ['NEW', { variable: 'NEW', value: 'n', type: 1 }]]]] });
  c.send({ type: 'type', id: 0, terminal: 1, text: 'env OWN\r' });
  const { process: number } = await opened;
  await said.until('OWN=mine!');
  assert.match(said.text, /there 90x20 one\r\n/);
  assert.equal(typeof said.pid, 'number');
  for (const [question, answer] of [['env NEW', 'NEW=n'], ['env FROM_SETTINGS', 'FROM_SETTINGS=yes'], ['folder', 'in ' + files], ['env VSCODE_NONCE', 'VSCODE_NONCE=abc']]) {
    c.send({ type: 'type', id: 0, terminal: 1, text: question + '\r' });
    await said.until(answer);
  }
  c.send({ type: 'resize', id: 0, terminal: 1, columns: 40, rows: 10 });
  await said.until('now 40x10');
  assert.equal(other.terminal(number).text, '');
  c.send({ type: 'type', id: 0, terminal: 1, text: 'exit 3\r' });
  assert.equal(await said.ended, 3);
  // Nothing happens with one that has ended.
  await c.ask('type', '/', { terminal: 1, text: 'folder\r' });
  assert.deepEqual(c.logs, []);
});

test('a program waits until its output was read', async t => {
  const { open, order } = await start(t);
  const c = await open(), said = c.terminal(1);
  await c.ask('open', '/', order);
  await said.until('there');
  c.send({ type: 'type', id: 0, terminal: 1, text: 'flood 900000\r' });
  c.send({ type: 'type', id: 0, terminal: 1, text: 'exit 0\r' });
  let before = -1;
  while (said.chars !== before || !before) {
    before = said.chars;
    await new Promise(done => setTimeout(done, 400));
  }
  assert(said.chars < 600000, `${said.chars} came without an answer`);
  let seen = 0;
  const reading = setInterval(() => {
    if (said.chars > seen) c.send({ type: 'seen', id: 0, terminal: 1, chars: said.chars - seen });
    seen = said.chars;
  }, 10);
  assert.equal(await said.ended, 0);
  clearInterval(reading);
  assert(said.text.replace(/[^x]/g, '').length >= 900000);
});

test('what cannot start says why', async t => {
  const { open, order } = await start(t);
  const c = await open();
  await assert.rejects(c.ask('open', '/', { ...order, shell: { path: '/no/such/shell' } }), /Path to shell executable ".*" does not exist/);
  await assert.rejects(c.ask('open', '/', { ...order, start: order.root + '/nowhere' }), /Starting directory \(cwd\) ".*nowhere" does not exist/);
  // The number is free again.
  const said = c.terminal(1);
  await c.ask('open', '/', order);
  await said.until('there');
});

test('the shells are those of the other computer', async t => {
  const { open } = await start(t);
  const c = await open();
  const settings = {
    ['terminal.integrated.profiles.' + system]: { Mine: { path: ['/no/such/shell', process.execPath], args: ['-i'], icon: 'star', overrideName: true, env: { A: 'b' } },
      Variable: { path: '${env:NODE_OF_TEST}' }, Gone: { path: '/no/such/shell' } },
    ['terminal.integrated.defaultProfile.' + system]: 'Mine',
  };
  const { system: name, shell: usual, profiles } = await c.ask('shells', '/', { settings });
  assert.equal(name, system);
  assert(usual);
  const mine = profiles.find(({ name }) => name === 'Mine');
  assert.deepEqual(mine, { name: 'Mine', path: process.execPath, args: ['-i'], env: { A: 'b' }, icon: 'star', overrides: true, usual: true, detected: false });
  assert(!profiles.some(({ name }) => name === 'Gone'));
  // Those of VS Code are there as well.
  if (system === 'windows') assert(profiles.some(({ name, detected }) => name === 'Command Prompt' && !detected));
  // Each computer has more shells than a setting names.
  assert(profiles.some(({ detected }) => detected));
});

test('a new connection goes on with a program', async t => {
  const { open, order } = await start(t);
  const c = await open(), said = c.terminal(1);
  const { process: number } = await c.ask('open', '/', order);
  await said.until('there');
  const next = await open(), again = next.terminal(7);
  // It could be the terminal of someone else by now.
  await assert.rejects(next.ask('attach', '/', { terminal: 7, process: number, pid: said.pid + 1, columns: 90, rows: 20 }), /expected/);
  await next.ask('attach', '/', { terminal: 7, process: number, pid: said.pid, columns: 90, rows: 20 });
  await again.until('there 90x20 one');
  assert.equal(again.pid, said.pid);
  next.send({ type: 'type', id: 0, terminal: 7, text: 'folder\r' });
  await again.until('in ');
  // The programs of a window end with it.
  await next.end();
  assert.equal(typeof await said.ended, 'number');
});

test('a program that was let go waits for another window', async t => {
  const { open, order, files } = await start(t);
  const c = await open(), said = c.terminal(1);
  await c.ask('open', '/', { ...order, keeps: true, secret: 'abc' });
  await said.until('there');
  assert.deepEqual((await c.ask('sessions', '/')), []);
  c.send({ type: 'detach', id: 0, terminal: 1 });
  // What was said last still counts when the window goes.
  await c.end();
  const next = await open(), [one, ...others] = await next.ask('sessions', '/');
  assert.deepEqual(others, []);
  assert.deepEqual([one.pid, one.secret, one.workspace, one.named], [said.pid, 'abc', 'files', false]);
  assert.equal(realpathSync.native(one.folder), files);
  await next.ask('attach', '/', { terminal: 2, process: one.process, pid: one.pid, columns: 90, rows: 20 });
  await next.terminal(2).until('there 90x20 one');
  assert.deepEqual((await next.ask('sessions', '/')), []);
  // The terminal was closed while nobody could say so.
  next.send({ type: 'detach', id: 0, terminal: 2 });
  const last = await open();
  await last.ask('end', '/', { process: one.process, pid: one.pid + 1 });
  assert.equal((await last.ask('sessions', '/')).length, 1);
  await last.ask('end', '/', { process: one.process, pid: one.pid });
  while ((await last.ask('sessions', '/')).length) await new Promise(done => setTimeout(done, 100));
});

test('the next window finds the terminals of one that has stopped', async t => {
  const { open, order } = await start(t);
  const c = await open(), root = order.root, numbers = [];
  for (const terminal of [1, 2, 3]) {
    const { process } = await c.ask('open', '/', { ...order, terminal, keeps: true, task: terminal === 3 });
    await c.terminal(terminal).until('there');
    numbers.push(process);
  }
  const [one, two, task] = numbers;
  await c.ask('arrange', '/', { root, groups: [
    { terminals: [{ process: one, width: 0.25, title: 'node', icon: 'star', color: 'terminal.ansiRed' }, { process: two, width: 0.75, name: 'Mine', title: 'node' }], selected: two },
    { terminals: [{ process: task, width: 1 }] },
  ] });
  await c.crash();
  const next = await open();
  assert.deepEqual(await next.ask('layout', root + '/other', { root: root + '/other' }), []);
  const groups = await next.ask('layout', '/', { root });
  assert.equal(groups.length, 1);
  assert.equal(groups[0].selected, two);
  assert.deepEqual(groups[0].terminals.map(({ process, title, named, icon, color, width }) => [process, title, named, icon, color, width]),
    [[one, 'node', false, 'star', 'terminal.ansiRed', 0.25], [two, 'Mine', true, undefined, undefined, 0.75]]);
});

test('a terminal from the last time goes on or begins again', async t => {
  const { open, order } = await start(t);
  const c = await open(), said = c.terminal(1);
  const { process } = await c.ask('open', '/', { ...order, keeps: true });
  await said.until('there');
  c.send({ type: 'detach', id: 0, terminal: 1 });
  await c.end();
  const next = await open(), kept = { process, pid: said.pid };
  assert.equal((await next.ask('open', '/', { ...order, terminal: 2, kept })).process, process);
  await next.terminal(2).until('there 90x20 one');
  assert.equal(next.terminal(2).pid, said.pid);
  // Its folder is gone as well.
  await next.ask('open', '/', { ...order, terminal: 3, kept: { process: 999, pid: 1 }, start: order.root + '/nowhere', anywhere: true });
  await next.terminal(3).until('there 90x20 one');
  // The end of the first try comes a moment later. It is not the end of this one.
  await new Promise(done => setTimeout(done, 600));
  next.send({ type: 'type', id: 0, terminal: 3, text: 'print still here\r' });
  assert.equal(await Promise.race([next.terminal(3).until('still here').then(() => 'goes on'), next.terminal(3).ended.then(code => `ended with ${code}`)]), 'goes on');
});

test('`code` in a terminal asks the window that shows it', async t => {
  const { open, order, files } = await start(t);
  const c = await open(), said = c.terminal(1), other = await open(), another = other.terminal(1);
  await c.ask('open', '/', order);
  await other.ask('open', '/', order);
  await Promise.all([said.until('there'), another.until('there')]);
  const uri = path => 'vscode-remote://test%2Bplain' + pathToFileURL(join(files, path)).pathname.replace(/^\/([A-Z]):/, (_, drive) => `/${drive.toLowerCase()}%3A`);
  const local = path => pathToFileURL(join(files, path)).href;
  const type = order => c.send({ type: 'type', id: 0, terminal: 1, text: `code ${JSON.stringify(order)}\r` });
  const plain = { diff: false, merge: false, add: false, remove: false, goto: false, reuse: false, fresh: false, roams: true, local: false };

  type({ type: 'open', fileURIs: [local('x.code-workspace'), local('a b.txt') + ':3'], folderURIs: [local('.')], gotoLineMode: true });
  const { request, ...first } = await c.order();
  assert.deepEqual(first, { type: 'code', command: 'open', ...plain, goto: true, targets: [
    { kind: 'folder', uri: uri('.') }, { kind: 'workspace', uri: uri('x.code-workspace') }, { kind: 'file', uri: uri('a b.txt') + '%3A3' } ] });
  await said.until('code 200');
  await c.ask('answers', '/', { request, text: '' });

  // It waits for the end of an editor, so nothing roams.
  const marker = join(files, 'marker');
  type({ type: 'open', fileURIs: [local('1'), local('2')], diffMode: true, waitMarkerFilePath: marker, remoteAuthority: null });
  const second = await c.order();
  assert.deepEqual([second.diff, second.roams, second.marker, second.local], [true, false, uri('marker'), true]);
  await c.ask('answers', '/', { request: second.request, text: '' });
  await c.ask('delete', marker);
  await said.until('code goes on');

  type({ type: 'openExternal', uris: ['https://example.com/a?b=c%20d#e'] });
  const link = await c.order();
  assert.deepEqual([link.command, link.link], ['external', 'https://example.com/a?b=c%20d#e']);
  await c.ask('answers', '/', { request: link.request, text: '' });

  type({ type: 'extensionManagement', list: { showVersions: true }, force: true });
  const list = await c.order();
  assert.deepEqual([list.command, list.list, list.install, list.uninstall, list.force], ['extensions', { versions: true }, [], [], true]);
  await c.ask('answers', '/', { request: list.request, text: 'one\ntwo' });
  await said.until('code 200 one\r\ntwo');
  type({ type: 'extensionManagement', install: ['a.b@1.2.3', local('c.vsix')], uninstall: ['d.e'] });
  const install = await c.order();
  assert.deepEqual([install.list, install.install, install.uninstall], [undefined, ['a.b@1.2.3', uri('c.vsix')], ['d.e']]);
  await c.ask('answers', '/', { request: install.request, error: 'Not now.' });
  await said.until('code 500 "Not now."');

  type({ type: 'status' });
  const status = await c.order();
  assert.equal(status.command, 'status');
  await c.ask('answers', '/', { request: status.request, text: 'fine' });
  await said.until('code 200 fine');
  // The other window has its own terminal, and heard nothing of this one.
  assert.deepEqual([other.orders, c.orders, c.logs], [[], [], []]);
});
