import assert from 'node:assert/strict';
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { createConnection, createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { setTimeout } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import { buildServer } from '../build-server.mjs';
import fixture from './remote-fixture/server.cjs';
import { link } from './remote-link.mjs';

const server = await buildServer();

/** A server with a folder of its own. */
async function serve(t) {
  const dir = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-')));
  const running = await fixture.startServer({ server, dir });
  t.after(async () => {
    await running.stop();
    rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  });
  return running;
}

async function start(t) {
  const { host, port, token, files } = await serve(t);
  const c = await link(() => ({ host, port, token }));
  t.after(c.end);
  return { ...c, files };
}

test('files of another computer are read and written', async t => {
  const { ask, files, states, facts, logs } = await start(t);
  const at = name => join(files, name);
  // Nobody has to wait for the connection before asking.
  const side = await ask('read', at('side.txt'), { limit: 1000 });
  assert.equal(side.text, 'there\n');
  assert.deepEqual([side.type, side.size], [1, 6]);
  assert.deepEqual(states, ['connecting', 'connected']);
  assert.match(facts[1].settings, /^\/.+\/data\/Machine\/settings\.json$/);
  assert.deepEqual(await ask('list', files), [['side.txt', 1]]);
  assert.deepEqual(await ask('stat', at('side.txt')), { type: 1, mtime: side.mtime, size: 6 });

  // Lines and zeros in a file are only bytes.
  const text = '{"a":1}\n\0ä\r\n'.repeat(30000), content = Buffer.from(text);
  const written = await ask('write', at('new/deep/a.txt'), {}, content);
  assert.equal(written.size, content.length);
  assert.equal(readFileSync(at('new/deep/a.txt'), 'utf8'), text);
  assert.equal((await ask('read', at('new/deep/a.txt'), { limit: 1e6 })).text, text);
  // One that is too large only tells its size.
  assert.equal((await ask('read', at('new/deep/a.txt'), { limit: 10 })).text, undefined);
  assert.equal((await ask('read', files, { limit: 10 })).type, 2);

  await ask('write', at('empty.txt'), { fresh: true }, Buffer.alloc(0));
  assert.equal((await ask('read', at('empty.txt'), { limit: 10 })).text, '');
  for (const [what, more] of [['write', Buffer.alloc(0)], ['mkdir']])
    await assert.rejects(ask(what, at('empty.txt'), { fresh: true }, more), { code: 'EntryExists' }, what);
  await assert.rejects(ask('rename', at('empty.txt'), { to: pathToFileURL(at('side.txt')).pathname }), { code: 'EntryExists' });
  await ask('rename', at('empty.txt'), { to: pathToFileURL(at('new/b.txt')).pathname });
  await ask('mkdir', at('new/c/d'), { fresh: true });
  assert.deepEqual((await ask('list', at('new'))).toSorted(), [['b.txt', 1], ['c', 2], ['deep', 2]]);
  await ask('delete', at('new'));
  await assert.rejects(ask('stat', at('new')), { code: 'EntryNotFound' });
  await assert.rejects(ask('dance', files), /Unknown question/);
  assert.deepEqual(logs, []);
});

test('a file that is read-only says so', async t => {
  const { ask, files } = await start(t);
  const path = join(files, 'side.txt');
  chmodSync(path, 0o444);
  await assert.rejects(ask('write', path, {}, Buffer.from('new')), { code: 'EntryWriteLocked' });
  assert.equal(readFileSync(path, 'utf8'), 'there\n');
  await ask('write', path, { unlock: true }, Buffer.from('new'));
  assert.equal(readFileSync(path, 'utf8'), 'new');
});

test('changes over there are told, but not in every folder', async t => {
  const { ask, files, watch, news, logs } = await start(t);
  // VS Code writes the letter of a drive like this.
  const path = pathToFileURL(files).pathname.replace(/^\/[A-Z]:/, drive => drive.toLowerCase());
  const file = (...names) => join(files, ...names);
  /** Every kind of change to a file that has come. It is written until it does. */
  const kinds = name => new Set(news.filter(([, at]) => at === `${path}/${name}`).map(([type]) => type));
  const until = async (done, again = () => {}) => {
    for (let i = 0; i < 100 && !done(); i++) { again(i); await setTimeout(100); }
    assert.ok(done(), JSON.stringify(news.slice(-20)));
  };
  mkdirSync(file('out'));
  mkdirSync(file('src'));
  watch([{ path, recursive: true, excludes: ['**/out/**'] }]);
  await until(() => kinds('side.txt').has(0), i => writeFileSync(file('side.txt'), 'new ' + i));
  writeFileSync(file('out', 'a.txt'), '');
  writeFileSync(file('src', 'a.txt'), '');
  await until(() => kinds('src/a.txt').has(1));
  await ask('delete', file('src'));
  await until(() => kinds('src').has(2));
  assert.equal(kinds('out/a.txt').size, 0);

  // Only what somebody still wants to know is watched.
  watch([{ path: `${path}/side.txt`, recursive: false, excludes: [] }]);
  writeFileSync(file('other.txt'), '');
  news.length = 0;
  await until(() => kinds('side.txt').size, i => writeFileSync(file('side.txt'), 'again ' + i));
  watch([]);
  assert.deepEqual(logs, []);
});

test('a folder can be full of files', async t => {
  const { ask, files } = await start(t);
  mkdirSync(join(files, 'many'));
  const names = Array.from({ length: 1500 }, (_, ix) => `file ${ix} ä.txt`);
  for (const name of names) writeFileSync(join(files, 'many', name), '');
  assert.deepEqual((await ask('list', join(files, 'many'))).map(([name]) => name).toSorted(), names.toSorted());
});

test('a connection that can never work says why', async t => {
  let asked = 0;
  const failure = async address => {
    asked = 0;
    const c = await link(() => { asked++; return address; });
    await assert.rejects(c.ask('stat', '/'));
    assert.equal(c.states.length, 2, c.states.join('\n'));
    await c.end();
    return c.states[1];
  };
  assert.equal(await failure({ error: { code: 'Unknown', text: 'No box today' } }), 'No box today');
  assert.equal(asked, 5);
  assert.equal(await failure({ error: { code: 'NotAvailable', text: 'Never' } }), 'Never');
  assert.equal(asked, 1);
  const other = createServer(socket => socket.on('error', () => {}).end('HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n'));
  await new Promise(done => other.listen(0, '127.0.0.1', done));
  t.after(() => other.close());
  const { port } = other.address();
  assert.equal(await failure({ host: '127.0.0.1', port, token: 'x' }), `There is no server of VS Code at 127.0.0.1:${port}.`);
  const there = await serve(t);
  assert.match(await failure({ host: there.host, port: there.port, token: 'wrong' }), /Unauthorized client refused/);
});

test('a lost connection comes back, and sooner if somebody wants it', async t => {
  const there = await serve(t), sockets = new Set();
  // The way to the server can be cut.
  const between = createServer(socket => {
    const on = createConnection(there.port, there.host);
    for (const [one, other] of [[socket, on], [on, socket]]) {
      sockets.add(one);
      one.on('error', () => {}).on('close', () => { sockets.delete(one); other.destroy(); }).pipe(other);
    }
  });
  const listen = port => new Promise(done => between.listen(port, '127.0.0.1', done));
  await listen(0);
  t.after(() => between.close());
  const { port } = between.address();
  const c = await link(() => ({ host: '127.0.0.1', port, token: there.token }));
  t.after(c.end);
  await c.until('connected');
  between.close();
  for (const socket of sockets) socket.destroy();
  await c.until('waiting');
  assert.deepEqual(c.states.slice(2, 4), ['lost', 'connecting']);
  // A question waits for the connection.
  const asked = c.ask('stat', there.files);
  await listen(port);
  const start = performance.now();
  c.now();
  assert.equal((await asked).type, 2);
  assert.ok(performance.now() - start < 4000);
  assert.equal(c.states.at(-1), 'connected');
});

test('the process ends with its window', async t => {
  const { host, port, token, files, log } = await serve(t);
  const c = await link(() => ({ host, port, token }));
  assert.equal((await c.ask('stat', files)).type, 2);
  assert.equal(await c.end(), 0);
  // Without a goodbye, the server would wait for hours.
  for (let i = 0; i < 100 && !log().includes('disconnected gracefully'); i++) await setTimeout(50);
  assert.match(log(), /disconnected gracefully/);
  // Also when nobody has ever answered.
  assert.equal(await (await link(() => new Promise(() => {}))).end(), 0);
});
