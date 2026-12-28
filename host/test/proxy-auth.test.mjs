import assert from 'node:assert/strict';
import { once } from 'node:events';
import { mkdirSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import test from 'node:test';
import { withSignIns } from '../src/proxy-auth.mjs';
import { launch, project } from './helpers.mjs';

const basic = (user, password) => 'Basic ' + Buffer.from(`${user}:${password}`).toString('base64');

/** A proxy with one page behind it. It keeps what others say about themselves. */
async function proxy(t, right, ...offers) {
  const page = createServer((_request, response) => response.end('hello'));
  const server = createServer();
  const said = [];
  server.on('connect', (request, socket) => {
    socket.on('error', () => {});
    said.push(request.headers['proxy-authorization']);
    if (right.includes(said.at(-1))) {
      socket.write('HTTP/1.1 200 Come in\r\n\r\n');
      return page.emit('connection', socket);
    }
    const lines = offers.map(offer => `Proxy-Authenticate: ${offer}\r\n`).join('');
    socket.end(`HTTP/1.1 407 Who are you?\r\n${lines}Connection: close\r\nContent-Length: 0\r\n\r\n`);
  });
  await once(server.listen(0, '127.0.0.1'), 'listening');
  t.after(() => server.close());
  const { port } = server.address();
  return { said, port, address: `http://127.0.0.1:${port}` };
}

async function start(t, { address }, more = {}) {
  const p = project(t);
  p.env = Object.fromEntries(['HTTP_PROXY', 'HTTPS_PROXY', 'NO_PROXY'].flatMap(name => [[name, ''], [name.toLowerCase(), '']]));
  p.env.DEBUG = 'https-proxy-agent,pac-proxy-agent';
  mkdirSync(join(p.dir, 'state'));
  writeFileSync(join(p.dir, 'state', 'settings.json'), JSON.stringify({ 'http.proxy': address, ...more }));
  const h = await launch(t, p, 'test/proxy-auth-fixture');
  return {
    h, visit: (...args) => h.send({ type: 'command', id: 'test.proxyAuth', args }),
    async asked(type, more) {
      const { requestId, ...event } = await h.next(type);
      assert.deepEqual(event, { type, secure: false, host: '127.0.0.1', port: Number(new URL(address).port), ...more });
      return { requestId };
    },
    async stop() { assert.doesNotMatch(await h.stop(), /secret|Basic |dGlja2V0/); },
  };
}

test('one answer opens a proxy for all requests of extensions', async t => {
  const right = basic('me', 'top:secret');
  const place = await proxy(t, [right], 'Basic realm="Somewhere, far"');
  const { h, visit, asked, stop } = await start(t, place);
  visit('fetch');
  h.result(await asked('proxySignIn', { tries: 0 }), { username: 'me', password: 'top:secret' });
  assert.deepEqual(await h.message(), ['hello']);
  assert.deepEqual(place.said.splice(0), [undefined, right]);
  // From now on nobody needs to ask.
  visit('https');
  assert.equal((await h.message()).length, 1);
  visit('fetch', 3);
  assert.deepEqual(await h.message(), ['hello', 'hello', 'hello']);
  assert.deepEqual(new Set(place.said), new Set([right]));
  await stop();
});

test('a proxy that refuses a password gets another one', async t => {
  const right = basic('me', 'secret');
  const place = await proxy(t, [right], 'Digest realm="x"', 'Basic realm="x"');
  const { h, visit, asked, stop } = await start(t, place);
  visit('https');
  h.result(await asked('proxySignIn', { tries: 0 }), { username: 'me', password: 'old secret' });
  h.result(await asked('proxySignIn', { tries: 1 }), { username: 'me', password: 'secret' });
  assert.equal((await h.message()).length, 1);
  assert.equal(place.said.at(-1), right);
  await stop();
});

test('without an answer a request fails and others can ask again', async t => {
  const place = await proxy(t, [], 'Basic realm="x"');
  const { h, visit, asked, stop } = await start(t, place);
  visit('fetch');
  h.result(await asked('proxySignIn', { tries: 0 }), null, false);
  assert.notDeepEqual(await h.message(), ['hello']);
  // Now it asks before the first try as well. The window has one no for both.
  visit('https');
  for (let round = 0; round < 2; round++) h.result(await asked('proxySignIn', { tries: 0 }), null, false);
  assert.deepEqual(await h.message(), [407]);
  assert.deepEqual(new Set(place.said), new Set([undefined]));
  await stop();
});

test('the account of the user comes before a password', async t => {
  const ticket = 'Negotiate dGlja2V0', right = basic('me', 'secret');
  const place = await proxy(t, [ticket, right], 'Negotiate', 'Basic realm="x"');
  const { h, visit, asked, stop } = await start(t, place);
  visit('fetch');
  h.result(await asked('proxyAccount', { password: true }), ticket);
  assert.deepEqual(await h.message(), ['hello']);
  // Each connection has a ticket of its own.
  for (let round = 0; round < 2; round++) {
    visit('https');
    h.result(await asked('proxyAccount', { password: true }), ticket);
    await h.message();
  }
  assert.deepEqual(place.said.splice(0), [undefined, ticket, ticket, ticket]);
  visit('https');
  h.result(await asked('proxyAccount', { password: true }), null, false);
  h.result(await asked('proxySignIn', { tries: 0 }), { username: 'me', password: 'secret' });
  await h.message();
  assert.equal(place.said.at(-1), right);
  await stop();
});

test('an extension in a process of its own can sign in', async t => {
  const right = basic('me', 'secret');
  const place = await proxy(t, [right], 'Basic realm="x"');
  const { h, visit, asked, stop } = await start(t, place, { 'extensions.experimental.affinity': { 'local.proxy-auth': 1 } });
  visit('fetch');
  h.result(await asked('proxySignIn', { tries: 0 }), { username: 'me', password: 'secret' });
  assert.deepEqual(await h.message(), ['hello']);
  h.send({ type: 'runtimeInfo' });
  assert.equal((await h.next('runtimeInfo')).extensions.find(({ id }) => id === 'local.proxy-auth').host, 'Extension Host 2');
  await stop();
});

test('another computer gets only what the user types for it', async () => {
  const asked = [];
  const service = withSignIns({ $other: () => 1 }, async message => {
    asked.push(message);
    return { ok: true, value: { username: 'me', password: 'secret' } };
  }, 'ssh-remote+box');
  assert.equal(service.there.$other(), 1);
  assert.equal(await service.there.$lookupKerberosAuthorization('http://proxy.invalid'), undefined);
  await service.there.$lookupAuthorization({ scheme: 'basic', host: 'proxy.invalid', port: 0, realm: 'x', isProxy: true, attempt: 1 });
  assert.deepEqual(asked, [{ type: 'proxySignIn', on: 'ssh-remote+box', secure: false, host: 'proxy.invalid', port: 0, tries: 0 }]);
});

test('nobody is asked for what a proxy does not take', async t => {
  const place = await proxy(t, [], 'NTLM', 'Digest realm="x"');
  const { h, visit, stop } = await start(t, place);
  visit('fetch', 2);
  assert.ok((await h.message()).every(answer => answer !== 'hello'));
  assert.equal(place.said.length, 2);
  await stop();
});
