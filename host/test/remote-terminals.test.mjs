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
  assert.deepEqual(mine, { name: 'Mine', path: process.execPath, args: ['-i'], env: { A: 'b' }, icon: 'star', overrides: true, usual: true });
  assert(!profiles.some(({ name }) => name === 'Gone'));
  // Those of VS Code are there as well.
  if (system === 'windows') assert(profiles.some(({ name }) => name === 'Command Prompt'));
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
