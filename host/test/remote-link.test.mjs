import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { setTimeout } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import { buildServer } from '../build-server.mjs';
import { createInput } from '../src/remote/input.mjs';
import fixture from './remote-fixture/server.cjs';

const program = resolve(import.meta.dirname, '../dist/link.mjs');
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

/** The app's side of the connection. `address` answers like the resolver of an extension. */
async function link(address) {
  const child = spawn(process.execPath, [program], { stdio: ['pipe', 'pipe', 'inherit'] });
  const states = [], logs = [], waiting = new Map(), changed = [];
  const send = (message, content) => {
    child.stdin.write(JSON.stringify({ ...message, bytes: content?.length }) + '\n');
    if (content) child.stdin.write(content);
  };
  const reading = (async () => {
    const next = createInput(child.stdout);
    for (let message; (message = await next());) {
      const { type, id, attempt, state, value, error, content } = message;
      if (type === 'address') Promise.resolve(address(attempt)).then(place => send({ type, attempt, ...place }));
      else if (type === 'log') logs.push(message.text);
      else if (type === 'state') { states.push(state === 'failed' ? message.text : state); changed.splice(0).forEach(f => f()); }
      else if (error) waiting.get(id).reject(Object.assign(new Error(error.text), { code: error.code }));
      else waiting.get(id).resolve(content === undefined ? value : { ...value, text: content.toString() });
    }
  })();
  let last = 0;
  send({ type: 'start', authority: 'test+plain' });
  return {
    states, logs, child,
    ask(type, path, more, content) {
      const answer = Promise.withResolvers();
      waiting.set(++last, answer);
      send({ type, id: last, path: path.startsWith('/') ? path : pathToFileURL(path).pathname, ...more }, content);
      return answer.promise;
    },
    async until(state) { while (!states.includes(state)) await new Promise(done => changed.push(done)); },
    async end() {
      const exit = new Promise(done => child.once('exit', done));
      child.stdin.end();
      await reading;
      return exit;
    },
  };
}

async function start(t) {
  const { host, port, token, files } = await serve(t);
  const c = await link(() => ({ host, port, token }));
  t.after(c.end);
  return { ...c, files };
}

test('files of another computer are read and written', async t => {
  const { ask, files, states, logs } = await start(t);
  const at = name => join(files, name);
  // Nobody has to wait for the connection before asking.
  const side = await ask('read', at('side.txt'), { limit: 1000 });
  assert.equal(side.text, 'there\n');
  assert.deepEqual([side.type, side.size], [1, 6]);
  assert.deepEqual(states, ['connecting', 'connected']);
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

test('a folder can be full of files', async t => {
  const { ask, files } = await start(t);
  mkdirSync(join(files, 'many'));
  const names = Array.from({ length: 1500 }, (_, ix) => `file ${ix} ä.txt`);
  for (const name of names) writeFileSync(join(files, 'many', name), '');
  assert.deepEqual((await ask('list', join(files, 'many'))).map(([name]) => name).toSorted(), names.toSorted());
});

test('a connection that can never work says why', async t => {
  const failure = async (address, open) => {
    const c = await link(() => address);
    const asked = c.ask('stat', '/');
    await assert.rejects(asked);
    assert.equal(c.states.length, 2, c.states.join('\n'));
    await c.end();
    return c.states[1];
  };
  assert.equal(await failure({ error: { code: 'Unknown', text: 'No box today' } }), 'No box today');
  const other = createServer(socket => socket.on('error', () => {}).end('HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n'));
  await new Promise(done => other.listen(0, '127.0.0.1', done));
  t.after(() => other.close());
  const { port } = other.address();
  assert.equal(await failure({ host: '127.0.0.1', port, token: 'x' }), `There is no server of VS Code at 127.0.0.1:${port}.`);
  const there = await serve(t);
  assert.match(await failure({ host: there.host, port: there.port, token: 'wrong' }), /Unauthorized client refused/);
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
