import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { getCACertificates } from 'node:tls';
import { launch, project } from './helpers.mjs';

async function start(t, user = {}, env = {}) {
  const p = project(t);
  p.preload = './test/network-probe.mjs';
  p.env = { CODE_GPUI_TEST_PROXY: 'MainThreadWorkspace', DEBUG: 'pac-proxy-agent', HTTP_PROXY: '', HTTPS_PROXY: '', NO_PROXY: '',
    http_proxy: '', https_proxy: '', no_proxy: '', ...env };
  for (const [dir, settings] of [[join(p.dir, 'state'), user], [join(p.root, '.vscode'), {
    'http.electronFetch': true, 'http.proxy': 'http://workspace.invalid', 'http.noProxy': ['*'], 'http.systemCertificates': false,
  }]]) {
    mkdirSync(dir);
    writeFileSync(join(dir, 'settings.json'), JSON.stringify(settings));
  }
  // The proxies that the system has, and the addresses that it was asked for.
  const system = {}, asked = [];
  let h;
  p.handle = event => {
    if (event.type !== 'systemProxy') return false;
    asked.push(event.url);
    h.result(event, system[event.url] ?? null, event.url in system);
    return true;
  };
  h = await launch(t, p, 'test/network-fixture');
  return {
    system, asked,
    async run(op, arg) {
      h.send({ type: 'command', id: 'test.network', args: [op, arg] });
      return h.message();
    },
    async stop(expected) {
      const log = await h.stop(expected);
      assert.doesNotMatch(log, /sensitive-user|sensitive-pass|sensitive-query/);
    },
  };
}

test('local HTTP uses user proxy, NO_PROXY and live updates without exposing credentials', async t => {
  const { run, stop } = await start(t, { 'http.proxy': 'http://sensitive-user:sensitive-pass@Proxy.invalid:8888',
    'http.noProxy': ['.internal.invalid:443'] }, { HTTPS_PROXY: 'https://other.invalid', NO_PROXY: '*' });
  const urls = ['https://external.invalid', 'https://service.internal.invalid', 'http://internal.invalid',
    'http://localhost:8000', 'http://127.0.0.1', 'http://[::1]'];
  const pac = 'PROXY proxy.invalid:8888';
  const expected = [pac, 'DIRECT', pac, 'DIRECT', 'DIRECT', 'DIRECT'];
  assert.deepEqual(await run('pac', urls), expected);
  assert.deepEqual((await run('agent', urls)).map(r => r.result), expected);
  assert.deepEqual(await run('fetch', urls[0]), {
    responses: ['ProxyAgent', 'AbortError', 'TypeError'], calls: { resolve: 0, load: 0 },
  });
  await run('settings', { proxy: 'socks5://socks.invalid', noProxy: ['bypass.invalid'] });
  assert.deepEqual(await run('pac', [urls[0], 'wss://bypass.invalid']), ['SOCKS5 socks.invalid:1080', 'DIRECT']);
  assert.equal((await run('agent', [urls[0]]))[0].result, 'SOCKS5 socks.invalid:1080');
  await run('settings', { noProxy: ['*'] });
  assert.deepEqual(await run('pac', [urls[0]]), ['DIRECT']);
  await run('settings', { proxySupport: 'off', systemCertificates: false, noProxy: ['bypass.invalid'] });
  assert.deepEqual(await run('pac', [urls[0]]), ['DIRECT']);
  assert.deepEqual(await run('fetch', urls[0]), {
    responses: ['No dispatcher', 'AbortError', 'TypeError'], calls: { resolve: 0, load: 0 },
  });
  assert.deepEqual(await run('certs'), { count: 0, valid: true });
  await stop();
});

test('environment proxy follows pinned scheme, suffix and port bypass rules', async t => {
  const { run, stop } = await start(t, {}, { HTTP_PROXY: 'http://fallback.invalid',
    HTTPS_PROXY: 'https://sensitive-user:sensitive-pass@Env.invalid', NO_PROXY: '.test.invalid:8443,internal.invalid' });
  const urls = ['https://service.test.invalid:8443', 'http://internal.invalid', 'https://test.invalid',
    'https://notinternal.invalid?q=sensitive-query'];
  const expected = ['DIRECT', 'DIRECT', 'HTTPS env.invalid:443', 'HTTPS env.invalid:443'];
  assert.deepEqual(await run('pac', urls), expected);
  assert.deepEqual((await run('agent', urls)).map(r => r.result), expected);
  assert.deepEqual(await run('pac', ['file:///tmp/a', 'invalid', 'https://[']), [null, null, null]);
  await stop();
});

test('without a proxy of the user, the system is asked once for each place', async t => {
  const { run, system, asked, stop } = await start(t);
  const urls = ['https://page.invalid/a?q=sensitive-query', 'http://page.invalid', 'http://localhost:3000'];
  Object.assign(system, { 'https://page.invalid': 'PROXY one.invalid:81; DIRECT', 'http://page.invalid': 'SOCKS5 two.invalid:1080' });
  const proxies = ['PROXY one.invalid:81; DIRECT', 'SOCKS5 two.invalid:1080', 'DIRECT'];
  assert.deepEqual(await run('pac', urls), proxies);
  assert.deepEqual(await run('agent', urls), proxies.map((result, ix) => ({ result, source: ix < 2 ? 'system' : 'localhost' })));
  assert.deepEqual(asked, ['https://page.invalid', 'http://page.invalid']);
  // Settings come first.
  await run('settings', { proxy: 'http://user.invalid:8080' });
  assert.deepEqual(await run('pac', [urls[1], 'https://other.invalid']), ['PROXY user.invalid:8080', 'PROXY user.invalid:8080']);
  await run('settings', { proxy: '', noProxy: ['other.invalid'] });
  assert.deepEqual(await run('pac', ['https://other.invalid']), ['DIRECT']);
  await run('settings', { noProxy: [] });
  assert.deepEqual(await run('pac', ['https://broken.invalid']), ['DIRECT']);
  assert.deepEqual(asked, ['https://page.invalid', 'http://page.invalid', 'https://broken.invalid']);
  await stop();
});

test('an unconfigured host resolves direct over RPC and loads real system certificates', async t => {
  const { run, stop } = await start(t);
  const url = 'https://unconfigured.invalid';
  assert.deepEqual(await run('agent', [url]), [{ result: 'DIRECT', source: 'system' }]);
  const certs = await run('certs');
  assert.equal(certs.valid, true);
  if (getCACertificates('system').length) assert.ok(certs.count > 0);
  assert.deepEqual(await run('fetch', url), {
    responses: ['Agent', 'AbortError', 'TypeError'], calls: { resolve: 0, load: 0 },
  });
  await stop();
});

test('the Node fetch patch requests host certificates when the Node CA source is disabled', async t => {
  const { run, stop } = await start(t, { 'http.systemCertificatesNode': false });
  assert.deepEqual(await run('fetch', 'https://alternate.invalid'), {
    responses: ['Agent', 'AbortError', 'TypeError'], calls: { resolve: 1, load: 1 },
  });
  await stop();
});

test('external URIs preserve web addresses and registered callbacks, translate wildcard listeners and reject unsafe resources', async t => {
  const { run, stop } = await start(t);
  const web = 'https://example.invalid/path?q=a#section';
  const app = 'code-gpui://gpui.network-fixture/callback';
  assert.deepEqual(await run('external', [web, 'http://localhost:1234/a', 'http://0.0.0.0:8080/a?q=1#b',
    'https://[::]:8181/path', app, 'https://sensitive-user:sensitive-pass@example.invalid', 'https://bad host/',
    'file:///private/a', 'vscode-remote://server/a', 'command:run', 'javascript:alert(1)', 'data:text/plain,x']),
  [web, 'http://localhost:1234/a', 'http://127.0.0.1:8080/a?q=1#b', 'https://[::1]:8181/path', app,
    null, null, 'code-gpui:workspace?file:///private/a', null, null, null, null]);
  await stop(/Error: Could not resolve external URI.*/g);
});
