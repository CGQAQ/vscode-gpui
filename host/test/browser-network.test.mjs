import assert from 'node:assert/strict';
import { once } from 'node:events';
import { mkdirSync, readdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { join } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { launch, project } from './helpers.mjs';

const loopback = '127.0.0.1';
const verify = 'codeGPUI.ports.verifyBrowserConnection';

async function serve(t, respond) {
  const clients = new Set(), requests = [];
  const server = createServer(client => {
    clients.add(client);
    client.on('close', () => clients.delete(client));
    client.on('error', () => client.destroy());
    let data = '';
    client.on('data', chunk => {
      data += chunk.toString('latin1');
      if (!data.includes('\r\n\r\n')) return;
      requests.push(data);
      respond(client, requests.length);
    });
  });
  server.listen(0, loopback);
  try { await once(server, 'listening'); }
  catch (error) {
    if (!['EPERM', 'EACCES'].includes(error.code)) throw error;
    t.skip('Local TCP listeners blocked by this environment');
    return;
  }
  t.after(() => {
    server.close();
    for (const client of clients) client.destroy();
  });
  return { port: server.address().port, requests };
}

async function forward(h, port) {
  h.command('remote.tunnel.forwardCommandPalette');
  h.result(await h.next('pick'), String(port));
  h.result(await h.next('modalMessage'), 1);
  const notice = await h.next('message');
  assert.match(notice.text, /^Forwarding 127\.0\.0\.1:/);
  return notice.text.split(' ')[1];
}

async function review(h, local, port) {
  h.command(verify);
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(item => item.label), [local + ' → ' + loopback + ':' + port]);
  h.result(pick, 0);
  const modal = await h.next('modalMessage');
  assert.ok(modal.detail.includes(local + ' → ' + loopback + ':' + port));
  assert.match(modal.detail, /HEAD \//);
  return modal;
}

test('a reviewed local HTTP forward uses the pinned browser proxy and sends only HEAD /', async t => {
  const target = await serve(t, client => {
    client.write('HTTP/1.1 302 Found\r\nLocation: /private\r\n');
    client.end('Set-Cookie: secret=hidden\r\n\r\nprivate response');
  });
  if (!target) return;
  const p = project(t);
  const trace = join(p.dir, 'trace');
  if (!process.env.CODE_GPUI_PROTOCOL_TRACE) {
    mkdirSync(trace);
    p.preload = './protocol/observe.mjs';
    p.env = { CODE_GPUI_PROTOCOL_TRACE: trace };
  }
  const h = await launch(t, p);
  h.command(verify);
  assert.match((await h.next('message')).text, /Forward a local HTTP port/);
  const local = await forward(h, target.port);
  h.result(await review(h, local, target.port), 0);
  h.result(await review(h, local, target.port), 1);
  assert.equal((await h.next('progress')).cancellable, true);
  assert.equal((await h.next('progress')).done, true);
  const notice = await h.next('message');
  assert.equal(notice.text, 'Browser connection verified at ' + local + ' · HTTP 302 (redirect not followed)');
  assert.deepEqual(target.requests, ['HEAD / HTTP/1.1\r\nHost: ' + local + '\r\nConnection: close\r\n\r\n']);
  const log = await h.stop();
  assert.doesNotMatch(log, /hidden|private response|Proxy-Authorization/i);
  if (p.preload) {
    const calls = JSON.parse(readFileSync(join(trace, readdirSync(trace)[0]), 'utf8'));
    for (const method of ['acquire', 'release']) assert.ok(calls.includes('ExtHostBrowserTunnelProxy.$' + method + 'NetworkProxy'), method);
    for (const method of ['open', 'write', 'read', 'end', 'close']) assert.ok(calls.includes('MainThreadBrowserTunnelProxy.$' + method + 'NetworkConnection'), method);
  }
});

test('a mismatched TLS leaf pin stops before CONNECT and any developer traffic', async t => {
  const target = await serve(t, client => client.end());
  if (!target) return;
  const p = project(t);
  const preload = join(p.dir, 'bad-pin.mjs');
  writeFileSync(preload, "import { TLSSocket } from 'node:tls';\nTLSSocket.prototype.getPeerCertificate = () => ({ raw: Buffer.from('wrong leaf') });\n");
  p.preload = pathToFileURL(preload).href;
  const h = await launch(t, p);
  h.result(await review(h, await forward(h, target.port), target.port), 1);
  assert.match((await h.next('message')).text, /Could not verify/);
  assert.deepEqual(target.requests, []);
  await h.stop();
});

test('oversized and malformed responses fail closed, then a new review can succeed', async t => {
  const target = await serve(t, (client, count) => client.end([
    'HTTP/1.1 200 OK\r\nX: ' + 'a'.repeat(16400) + '\r\n\r\n',
    'HTTP/1.1 200 OK\r\nbad header: secret\r\n\r\n',
    'HTTP/1.1 204 No Content\r\n\r\n',
  ][count - 1]));
  if (!target) return;
  const h = await launch(t, project(t));
  const local = await forward(h, target.port);
  for (const pattern of [/Could not verify/, /Could not verify/, /HTTP 204/]) {
    h.result(await review(h, local, target.port), 1);
    assert.match((await h.next('message')).text, pattern);
  }
  assert.equal(target.requests.length, 3);
  await h.stop();
});

test('cancelling and disposing the extension tunnel tear down an in-flight request', { timeout: 10000 }, async t => {
  const pending = [Promise.withResolvers(), Promise.withResolvers()];
  const target = await serve(t, (client, count) => pending[count - 1].resolve(client));
  if (!target) return;
  const h = await launch(t, project(t), 'test/ports-fixture');
  const run = (...args) => h.send({ type: 'command', id: 'ports.test', args });
  run('open', { remoteAddress: { host: loopback, port: target.port } });
  h.result(await h.next('modalMessage'), 1);
  assert.match((await h.next('message')).text, /^Forwarding/);
  const { local } = await h.message();
  for (const [i, request] of pending.entries()) {
    h.result(await review(h, local, target.port), 1);
    const progress = await h.next('progress');
    const socket = await request.promise;
    const closed = once(socket, 'close', { signal: AbortSignal.timeout(3000) });
    if (i === 0) h.send({ type: 'cancelProgress', id: progress.id });
    else run('close', 0);
    assert.equal((await h.next('progress')).done, true);
    await closed;
  }
  assert.equal(await h.message(), true);
  h.command(verify);
  assert.match((await h.next('message')).text, /Forward a local HTTP port/);
  await h.stop();
});

test('HTTPS and extension-delegated tunnels are never offered for the HTTP check', async t => {
  const target = await serve(t, client => client.end());
  if (!target) return;
  const h = await launch(t, project(t), 'test/ports-fixture');
  const run = (...args) => h.send({ type: 'command', id: 'ports.test', args });
  const remoteAddress = { host: loopback, port: target.port };
  run('open', { remoteAddress, protocol: 'https' });
  h.result(await h.next('modalMessage'), 1);
  assert.match((await h.next('message')).text, /^Forwarding/);
  assert.equal((await h.message()).protocol, 'https');
  h.command(verify);
  assert.match((await h.next('message')).text, /Forward a local HTTP port/);
  run('close', 0);
  assert.equal(await h.message(), true);
  run('provider', { localAddress: loopback + ':' + target.port });
  assert.equal(await h.message(), true);
  run('open', { remoteAddress: { host: loopback, port: target.port === 3000 ? 3001 : 3000 } });
  h.result(await h.next('modalMessage'), 2);
  assert.match((await h.next('message')).text, /^Forwarding/);
  assert.equal((await h.message()).local, loopback + ':' + target.port);
  h.command(verify);
  assert.match((await h.next('message')).text, /Forward a local HTTP port/);
  assert.deepEqual(target.requests, []);
  await h.stop();
});

test('replacing the trusted workspace during a request promptly closes the data path', { timeout: 10000 }, async t => {
  const request = Promise.withResolvers();
  const target = await serve(t, client => request.resolve(client));
  if (!target) return;
  const p = project(t);
  const h = await launch(t, p);
  h.result(await review(h, await forward(h, target.port), target.port), 1);
  const socket = await request.promise;
  const closed = once(socket, 'close', { signal: AbortSignal.timeout(3000) });
  renameSync(p.root, p.root + '-original');
  mkdirSync(p.root);
  await closed;
  assert.match((await h.next('message')).text, /Could not verify/);
  await h.stop();
});
