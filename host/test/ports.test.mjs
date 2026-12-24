import assert from 'node:assert/strict';
import { once } from 'node:events';
import { mkdirSync, writeFileSync } from 'node:fs';
import { connect, createServer } from 'node:net';
import { join } from 'node:path';
import test from 'node:test';
import { createTunnels } from '../src/tunnels.mjs';
import { launch, project } from './helpers.mjs';

const loopback = '127.0.0.1';
const options = (port, host = loopback) => ({ remoteAddress: { host, port } });
const forward = 'remote.tunnel.forwardCommandPalette';
const stop = 'remote.tunnel.closeCommandPalette';

async function session(t, settings) {
  const p = project(t);
  if (settings) {
    mkdirSync(join(p.root, '.vscode'));
    writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  }
  const h = await launch(t, p, 'test/ports-fixture');
  const start = (...args) => h.send({ type: 'command', id: 'ports.test', args });
  const run = (...args) => { start(...args); return h.message(); };
  const notification = async pattern => assert.match((await h.next('message')).text, pattern);
  return { h, start, run, notification };
}

test('invalid, public and non-loopback requests fail before any review or provider call', async t => {
  const { h, run } = await session(t);
  for (const value of [options(3000, '0.0.0.0'), options(3000, 'example.invalid'), options(3000, 'localhost.example'),
    options(3000, '::ffff:127.0.0.1'), options(0), options(65536), options(1.2), options('9000'),
    { ...options(8080), privacy: 'public' }, { ...options(8080), public: true },
    { ...options(8080), localAddressPort: 80 }, { ...options(8080), protocol: 'file' }]) {
    assert.match((await run('open', value)).error, /private loopback|unprivileged/);
  }
  assert.deepEqual(await run('state'), { list: [], log: [] });
  assert.ok(!h.pendingTypes().includes('modalMessage'));
  await h.stop();
});

test('port attributes match numeric and half-open selectors and never silently forward or open a browser', async t => {
  const { h, start, run } = await session(t, { 'remote.portsAttributes': {
    '8082': { label: 'User label', onAutoForward: 'ignore' },
  } });
  const declined = async port => {
    start('open', { ...options(port), label: 'untrusted\nline\u202e' });
    const modal = await h.next('modalMessage');
    assert.equal(modal.level, 'warn');
    assert.match(modal.detail, /Requested by local\.ports-test/);
    assert.ok(!modal.detail.includes('untrusted\n'));
    h.result(modal, 0);
    assert.match((await h.message()).error, /cannot open tunnel/);
    return modal.detail;
  };
  await run('attributes', { selector: { portRange: [8080, 8081] }, action: 4 });
  assert.match(await declined(8080), /Silent forwarding/);
  assert.doesNotMatch(await declined(8081), /Silent forwarding/);
  await run('attributes', { selector: { portRange: 8081 }, action: 2 });
  assert.match(await declined(8081), /No browser will open/);
  await run('attributes', { selector: { portRange: 8082 }, action: 4 });
  assert.match(await declined(8082), /User label[\s\S]*marked to be ignored/);
  await run('attributes');
  assert.doesNotMatch(await declined(8081), /browser/);
  assert.deepEqual(await run('state'), { list: [], log: [['attributes', 8080], ['attributes', 8081]] });
  await h.stop();
});

test('an extension tunnel provider requires separate approval and disposes both ways', async t => {
  const { h, start, run, notification } = await session(t);
  await run('provider', { localAddress: { host: 'localhost', port: 45001 } });
  start('open', options(3101));
  const modal = await h.next('modalMessage');
  assert.match(modal.detail, /Optional extension provider: local\.ports-test/);
  assert.equal(modal.buttons[2].label, 'Use Extension Provider');
  h.result(modal, 2);
  await notification(/Forwarding 127\.0\.0\.1:45001/);
  assert.equal((await h.message()).local, '127.0.0.1:45001');
  const state = await run('state');
  assert.equal(state.list.length, 1);
  assert.deepEqual(state.log, [['provide', { ...options(3101), label: '', public: false, privacy: 'private', protocol: 'http' },
    { elevationRequired: false }, false], 'changed']);
  await run('end', 3101);
  assert.deepEqual((await run('state')).log.slice(2).sort(), ['changed', 'disposed 0', 'provider disposed']);
  start('open', options(3102));
  h.result(await h.next('modalMessage'), 2);
  await notification(/Forwarding/);
  await h.message();
  await run('provider');
  const after = await run('state');
  assert.equal(after.list.length, 0);
  assert.equal(after.log.filter(x => x === 'provider disposed').length, 2);
  await h.stop();
});

test('public or malformed provider addresses are disposed and never advertised', async t => {
  const { h, start, run } = await session(t);
  for (const [index, value] of [{ localAddress: 'https://example.invalid' }, { localAddress: '0.0.0.0:4000' },
    { localAddress: '127.0.0.1:4000', public: true }, { localAddress: '127.0.0.1:4000', privacy: 'public' }].entries()) {
    await run('provider', value);
    start('open', options(3200 + index));
    h.result(await h.next('modalMessage'), 2);
    assert.match((await h.message()).error, /private loopback/);
    const state = await run('state');
    assert.equal(state.list.length, 0);
    assert.equal(state.log.filter(x => x === 'provider disposed').length, index + 1);
  }
  await h.stop();
});

test('remote candidate callbacks filter only supplied loopback endpoints and never initiate forwarding', async () => {
  const filtered = [];
  const choices = [];
  let invalidate;
  const ports = createTunnels({
    ext: { ExtHostTunnelService: { $applyCandidateFilter: async list => {
      filtered.push(list);
      await invalidate?.();
      return list.slice(0, 1);
    } } },
    extensions: [{ identifier: { value: 'local.factory' }, enabledApiProposals: ['tunnelFactory'] }], request: async request => {
      if (request.type === 'nativeCommand') return { ok: true };
      choices.push(request.items?.map(item => item.label));
      return { ok: false };
    }, send: message => assert.deepEqual(message, { type: 'ports', ports: [] }, 'Unexpected automatic action'), newSource: () => ({ token: {}, dispose() {} }),
  });
  const { service, commands } = ports;
  assert.equal(service.$hasTunnelProvider(), false);
  await service.$setTunnelProvider({ owner: 'local.factory', privacyOptions: [{ id: 'public' }] }, true);
  assert.equal(service.$hasTunnelProvider(), false);
  await service.$setTunnelProvider({ owner: 'local.factory', privacyOptions: [{ id: 'private' }] }, true);
  assert.equal(service.$hasTunnelProvider(), true);
  await service.$setTunnelProvider(undefined, false);
  assert.equal(service.$hasTunnelProvider(), false);
  service.$setRemoteTunnelService(333);
  service.$setCandidateFilter();
  const sample = [{ host: 'localhost', port: 8080 }, { host: '::1', port: 9000 },
    { host: '127.0.0.1', port: 3100, pid: 333 }, { host: '::', port: 3101 }];
  // Neither None nor Output accepts process candidates. Check the actual
  // picker before a subsequent change of source resets its candidate list.
  for (const source of [0, 2]) {
    service.$setCandidatePortSource(source);
    service.$onFoundNewCandidates(sample);
    await commands.get(forward)();
  }
  assert.deepEqual(choices, [undefined, undefined]);
  service.$setCandidatePortSource(3);
  service.$onFoundNewCandidates(sample);
  assert.deepEqual(filtered, []);
  await commands.get(forward)();
  assert.deepEqual(filtered, [[{ host: loopback, port: 8080 }, { host: '::1', port: 9000 }]]);
  assert.deepEqual(choices.at(-1), ['Enter a port...', '127.0.0.1:8080']);
  invalidate = async () => {
    await Promise.resolve();
    service.$onFoundNewCandidates([]);
  };
  await commands.get(forward)();
  assert.equal(filtered.length, 2);
  assert.equal(choices.length, 4);
  assert.equal(choices.at(-1), undefined);
  assert.deepEqual(service.$getTunnels(), []);
  await ports.shutdown();
});

test('removing a provider during a pending request retires its late result', async t => {
  const { h, start, run } = await session(t);
  await run('provider', { localAddress: '127.0.0.1:45009', delay: true });
  start('open', options(3501));
  h.result(await h.next('modalMessage'), 2);
  assert.equal(await h.message(), 'waiting');
  await run('provider');
  start('release');
  const replies = [await h.message(), await h.message()];
  assert.ok(replies.includes(true));
  assert.match(replies.find(item => item.error)?.error, /cannot open tunnel/);
  assert.deepEqual((await run('state')).list, []);
  assert.ok((await run('state')).log.includes('provider disposed'));
  await h.stop();
});

async function echo(t) {
  const clients = new Set();
  const server = createServer(client => {
    clients.add(client);
    client.on('close', () => clients.delete(client));
    client.on('error', () => client.destroy());
    client.pipe(client);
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
  return { port: server.address().port, clients };
}

async function connection(t, local) {
  assert.match(local, /^127\.0\.0\.1:\d+$/);
  const client = connect(Number(local.split(':')[1]), loopback);
  t.after(() => client.destroy());
  await once(client, 'connect', { signal: AbortSignal.timeout(3000) });
  const bytes = Buffer.from([0, 255, 123, 9, 10]);
  client.write(bytes);
  const [reply] = await once(client, 'data', { signal: AbortSignal.timeout(3000) });
  assert.deepEqual(reply, bytes);
  return client;
}

test('a real approved extension forward carries bytes only after a client connects and stops with its handle', async t => {
  const target = await echo(t);
  if (!target) return;
  const { h, run, start, notification } = await session(t);
  const request = { ...options(target.port, 'localhost'), localAddressPort: target.port, protocol: 'https' };
  start('open', request);
  const review = await h.next('modalMessage');
  assert.ok(review.detail.includes('127.0.0.1:' + target.port + ' or a temporary port if busy'));
  assert.deepEqual((await run('state')).list, []);
  assert.match((await run('open', request)).error, /under review/);
  h.result(review, 1);
  await notification(/Forwarding/);
  const handle = await h.message();
  assert.equal(handle.protocol, 'https');
  assert.notEqual(handle.local, loopback + ':' + target.port);
  assert.equal(target.clients.size, 0);
  const client = await connection(t, handle.local);
  assert.equal(target.clients.size, 1);
  const state = await run('state');
  assert.deepEqual(state.list, [{ remoteAddress: { host: loopback, port: target.port },
    localAddress: handle.local, public: false, privacy: 'private', protocol: 'https' }]);
  await run('mutate', { index: 0, port: 1 });
  const closed = once(client, 'close', { signal: AbortSignal.timeout(3000) });
  await run('close', 0);
  await closed;
  assert.deepEqual(await run('state'), { list: [], log: ['changed', 'disposed 0', 'changed'] });
  await h.stop();
});

test('palette review, address copy, manual stop and workspace shutdown own only their current listener', async t => {
  const target = await echo(t);
  if (!target) return;
  const { h, run, start, notification } = await session(t);
  start('open', options(target.port));
  h.result(await h.next('modalMessage'), 1);
  await notification(/Forwarding/);
  const first = await h.message();
  h.command('remote.tunnel.copyAddressCommandPalette');
  const menu = await h.next('pick');
  assert.ok(menu.items[0].label.startsWith(first.local));
  h.result(menu, 0);
  const copy = await h.next('clipboard');
  assert.deepEqual([copy.operation, copy.text], ['write', first.local]);
  h.result(copy, true);
  h.command(stop);
  h.result(await h.next('pick'), 0);
  await notification(/Stopped forwarding/);
  assert.deepEqual((await run('state')).list, []);
  h.command(forward);
  h.result(await h.next('pick'), String(target.port));
  const modal = await h.next('modalMessage');
  assert.match(modal.detail, /Requested from the Ports command/);
  h.result(modal, 1);
  await notification(/Forwarding/);
  await run('close', 0);
  const [next] = (await run('state')).list;
  const client = await connection(t, next.localAddress);
  const closed = once(client, 'close', { signal: AbortSignal.timeout(3000) });
  await h.stop();
  await closed;
});

test('the Ports view names, moves and stops a port, and changes its protocol', async t => {
  const target = await echo(t);
  if (!target) return;
  const { h, run, start, notification } = await session(t);
  // The view gets every change. Only the newest matters here.
  const rows = async check => {
    for (;;) {
      const { ports } = await h.next('ports');
      if (check(ports)) return ports;
    }
  };
  const input = async (kind, value) => {
    const asked = await h.next('portInput');
    assert.equal(asked.kind, kind);
    h.result(asked, value);
    return asked;
  };
  h.command('remote.tunnel.forwardInline');
  await input('new', String(target.port));
  h.result(await h.next('modalMessage'), 1);
  await notification(/Forwarding/);
  const [port] = await rows(ports => ports.length === 1);
  assert.deepEqual(port, { key: loopback + ':' + target.port, port: target.port, label: '',
    address: port.address, protocol: 'http', origin: 'User Forwarded' });

  // An extension names the port like VS Code does, and gets the new name.
  start('execute', ['remote.tunnel.label', { tunnelRemoteHost: 'localhost', tunnelRemotePort: target.port }]);
  assert.equal((await input('label', 'Site')).value, String(target.port));
  assert.deepEqual(await h.message(), { port: target.port, label: 'Site' });
  assert.equal((await rows(ports => ports[0].label))[0].label, 'Site');

  // The selected row is meant without a port. The review isn't repeated.
  h.command('remote.tunnel.changeLocalPort');
  await input('selected', port.key);
  await input('localPort', '0');
  await notification(/Forwarding/);
  const [moved] = await rows(ports => ports.length && ports[0].address !== port.address);
  assert.equal(moved.label, 'Site');
  await connection(t, moved.address);

  h.command('remote.tunnel.setProtocolHttps');
  await input('selected', port.key);
  assert.equal((await rows(ports => ports[0].protocol === 'https'))[0].address, moved.address);

  // The link has the new protocol. Only the user's own click may skip the question.
  const { address } = moved, url = 'https://' + address;
  h.command('remote.tunnel.open');
  await input('selected', port.key);
  const page = await h.next('openExternal');
  assert.deepEqual([page.url, page.clicked], [url, true]);
  h.result(page, null);
  start('execute', ['remote.tunnel.open', { tunnelRemoteHost: 'localhost', tunnelRemotePort: target.port }]);
  const asked = await h.next('openExternal');
  assert.deepEqual([asked.url, asked.clicked], [url, false]);
  h.result(asked, null);
  await h.message();
  h.command('remote.tunnel.openPreview');
  await input('selected', port.key);
  const tab = await h.next('browserTab');
  assert.deepEqual([tab.op, tab.url], ['open', url + '/']);
  h.result(tab, null, false);
  h.command('remote.tunnel.copyAddressInline');
  await input('selected', port.key);
  const copy = await h.next('clipboard');
  assert.equal(copy.text, address);
  h.result(copy, null);

  h.command('remote.tunnel.closeInline');
  await input('selected', port.key);
  await rows(ports => !ports.length);
  await notification(/Stopped forwarding/);
  assert.deepEqual((await run('state')).list, []);
  await h.stop();
});

test('retiring a workspace cancels pending review and ignores its stale approval', async t => {
  const p = project(t);
  const h = await launch(t, p, 'test/ports-fixture');
  h.send({ type: 'command', id: 'ports.test', args: ['open', options(4077)] });
  const pending = await h.next('modalMessage');
  h.send({ type: 'workspaceChanged', folders: [{ path: p.root, name: 'Renamed' }], revision: 1 });
  h.result(pending, 1);
  assert.match((await h.message()).error, /cannot open tunnel/);
  h.send({ type: 'command', id: 'ports.test', args: ['state'] });
  assert.deepEqual(await h.message(), { list: [], log: [] });
  await h.stop();
});
