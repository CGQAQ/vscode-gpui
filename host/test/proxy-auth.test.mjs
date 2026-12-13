import assert from 'node:assert/strict';
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const proxy = 'https://relay.invalid:8443';
const redacted = /sample|example|private-path|private-query|untrusted-challenge-value|c2FtcGxlOmV4YW1wbGU=/;
const first = { proxy, approved: null };
const second = { proxy, approved: true };

async function fixture(t, options = {}, env = {}) {
  const p = project(t);
  p.preload = './test/proxy-auth-fixture/preload.mjs';
  p.env = { CODE_GPUI_TEST_PROXY: 'MainThreadWorkspace', HTTPS_PROXY: '', HTTP_PROXY: '', NO_PROXY: '',
    https_proxy: '', http_proxy: '', no_proxy: '', DEBUG: 'https-proxy-agent,pac-proxy-agent', ...env };
  for (const [dir, settings] of [[join(p.dir, 'state'), {
    'http.proxy': proxy, 'http.systemCertificates': false, ...options,
  }], [join(p.root, '.vscode'), { 'http.proxy': 'https://untrusted.invalid', 'http.proxySupport': 'off' }]]) {
    mkdirSync(dir);
    writeFileSync(join(dir, 'settings.json'), JSON.stringify(settings));
  }
  const h = await launch(t, p, 'test/proxy-auth-fixture');
  const run = (...args) => h.send({ type: 'command', id: 'test.proxyAuth', args });
  const prompt = async (button, expected = proxy) => {
    const modal = await h.next('modalMessage');
    assert.ok(modal.detail.includes('Proxy ' + expected + '\nConnection to https://service.invalid'));
    assert.doesNotMatch(JSON.stringify(modal), redacted);
    assert.ok(modal.buttons[0].isCloseAffordance);
    assert.equal(modal.buttons[1].label, button);
    return modal;
  };
  const field = async name => {
    const event = await h.next('pick');
    assert.ok(event.options.password);
    assert.match(event.title, new RegExp(name));
    assert.doesNotMatch(JSON.stringify(event), redacted);
    return event;
  };
  const approve = async (endpoint = proxy) => {
    h.result(await prompt('Enter Credentials', endpoint), 1);
    h.result(await field('username'), 'sample');
    h.result(await field('password'), 'example');
    h.result(await prompt('Send Once', endpoint), 1);
  };
  const stop = async () => {
    assert.doesNotMatch(await h.stop(), redacted);
    const root = join(p.dir, 'state');
    for (const file of readdirSync(root, { recursive: true, withFileTypes: true })) {
      if (file.isFile()) assert.doesNotMatch(readFileSync(join(file.parentPath, file.name), 'utf8'), redacted);
    }
  };
  return { h, run, prompt, field, approve, stop };
}

test('407 Basic is approved once per CONNECT with masked values on real fetch and HTTPS patches', async t => {
  const { h, run, approve, stop } = await fixture(t);
  for (const op of ['fetch', 'https', 'fetch']) {
    run(op);
    await approve();
    assert.deepEqual(await h.message(), [first, second]);
    run(op, 'ok');
    assert.deepEqual(await h.message(), [first]);
  }
  await stop();
});

test('no preemptive or repeated auth, no Kerberos lookup, and no credential reuse across shared agents', async t => {
  const { h, run, approve, stop } = await fixture(t);
  for (const op of ['fetch', 'https']) {
    run(op, 'rejected');
    await approve();
    assert.deepEqual(await h.message(), [first, second]);
    run(op, 'kerberos');
    assert.deepEqual(await h.message(), [first]);
    run(op);
    const offered = await h.next('modalMessage');
    h.result(offered, 0);
    assert.deepEqual(await h.message(), [first]);
  }
  run('spoof');
  assert.equal(await h.message(), true);
  run('https', 'switched');
  assert.deepEqual(await h.message(), [first]);
  run('custom');
  assert.deepEqual(await h.message(), [first]);
  await stop();
});

test('cancelling any prompt, invalid Basic usernames or explicit revocation discard both fields', async t => {
  const { h, run, prompt, field, stop } = await fixture(t);
  for (const fail of ['username', 'invalid', 'password', 'send', 'progress']) {
    run('fetch');
    h.result(await prompt('Enter Credentials'), 1);
    const username = await field('username');
    h.result(username, fail === 'invalid' ? 'sample:name' : 'sample', fail !== 'username');
    if (!['username', 'invalid'].includes(fail)) {
      const password = await field('password');
      if (fail === 'progress') {
        let state;
        do { state = await h.next('progress'); } while (state.done);
        while (h.pendingTypes().includes('progress')) state = await h.next('progress');
        assert.ok(state.cancellable && !state.done);
        h.send({ type: 'cancelProgress', id: state.id });
        assert.equal((await h.next('dismissPick')).requestId, password.requestId);
        h.result(password, 'example');
      } else {
        h.result(password, 'example', fail !== 'password');
        if (fail === 'send') h.result(await prompt('Send Once'), 0);
      }
    }
    assert.deepEqual(await h.message(), [first]);
  }
  await stop();
});

test('aborting a live request dismisses the secret prompt and ignores late input', async t => {
  const { h, run, prompt, field, stop } = await fixture(t);
  run('fetch');
  h.result(await prompt('Enter Credentials'), 1);
  h.result(await field('username'), 'sample');
  const password = await field('password');
  run('cancel');
  assert.equal((await h.next('dismissPick')).requestId, password.requestId);
  h.result(password, 'example');
  assert.deepEqual(await h.message(), [first]);
  await stop();
});

test('changing proxy settings while consent is open revokes the original request', async t => {
  const { h, run, prompt, field, approve, stop } = await fixture(t);
  run('fetch');
  h.result(await prompt('Enter Credentials'), 1);
  h.result(await field('username'), 'sample');
  h.result(await field('password'), 'example');
  const consent = await prompt('Send Once');
  const other = 'https://new-relay.invalid';
  run('settings', other);
  const changes = [await h.message(), await h.message()];
  assert.ok(changes.includes('changed'));
  assert.deepEqual(changes.find(Array.isArray), [first]);
  h.result(consent, 1);
  run('fetch');
  await approve(other);
  assert.deepEqual(await h.message(), [{ proxy: other, approved: null }, { proxy: other, approved: true }]);
  await stop();
});

test('Basic follows explicit support, transport security, bypass and configured authorization settings', async t => {
  for (const [settings, count] of [
    [{ 'http.proxy': 'http://plaintext.invalid:3128' }, 1],
    [{ 'http.proxySupport': 'off' }, 0],
    [{ 'http.noProxy': ['service.invalid'] }, 0],
    [{ 'http.proxyStrictSSL': false }, 1],
    [{ 'http.proxyAuthorization': 'configured-by-user' }, 1],
    [{ 'http.proxy': '' }, 0],
  ]) {
    const { h, run, stop } = await fixture(t, settings);
    run('fetch');
    const requests = await h.message();
    assert.equal(requests.length, count);
    assert.ok(requests.every(r => r.approved === null));
    assert.ok(!h.pendingTypes().includes('modalMessage'));
    await stop();
  }
});

test('a loopback-only environment proxy is named and warns that HTTP is unencrypted', async t => {
  const local = 'http://127.0.0.1:8080';
  const { h, run, prompt, stop } = await fixture(t, {}, { HTTPS_PROXY: local });
  run('settings', '');
  assert.equal(await h.message(), 'changed');
  run('fetch');
  const offer = await prompt('Enter Credentials', local);
  assert.match(offer.detail, /not encrypted/);
  h.result(offer, 0);
  assert.deepEqual(await h.message(), [{ proxy: local, approved: null }]);
  await stop();
});

test('offline native probe uses just one synthetic retry', async t => {
  const { h, run, approve, stop } = await fixture(t);
  run('native');
  await approve();
  assert.equal(await h.message(), 'one approved proxy retry');
  await stop();
});

test('native fetch redirects cannot reuse the first approved origin for a different CONNECT', async t => {
  const { h, run, stop } = await fixture(t);
  run('fetch', 'redirect');
  assert.deepEqual(await h.message(), [first, first]);
  assert.ok(!h.pendingTypes().includes('modalMessage'));
  await stop();
});

test('https.request(url, {host}) retains the URL hostname for proxy approval', async t => {
  const { h, run, approve, stop } = await fixture(t);
  run('host-alias');
  await approve();
  assert.deepEqual(await h.message(), [first, second]);
  await stop();
});

test('withoutProxyAuthorization also suppresses nested calls, then releases the async scope', async t => {
  const { h, run, approve, stop } = await fixture(t);
  run('custom', 'nested');
  assert.deepEqual(await h.message(), [first]);
  assert.ok(!h.pendingTypes().includes('modalMessage'));
  run('fetch');
  await approve();
  assert.deepEqual(await h.message(), [first, second]);
  await stop();
});
