// Extensions of a window that has a folder of another computer.
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { createConnection } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { buildServer } from '../build-server.mjs';
import { createGate, readMode, restrict } from '../src/restricted.mjs';
import { launch, project } from './helpers.mjs';

const server = await buildServer();
const remote = resolve(import.meta.dirname, 'remote-fixture');
const mode = (authority, support = {}) => JSON.stringify({ support, inside: [], remote: authority });

test('only what finds the way to the other computer runs here', () => {
  const item = (name, more, isBuiltin = false) => ({ rootIndex: 0, label: text => text, info: { id: 'Test.' + name },
    description: { publisher: 'Test', name, main: './main.js', ...more, isBuiltin } });
  const trusted = { capabilities: { untrustedWorkspaces: { supported: true } } };
  const items = [
    item('resolver', { activationEvents: ['onResolveRemoteAuthority:test'], extensionDependencies: ['test.Helper', 'test.gone'] }),
    item('helper', { extensionDependencies: ['test.deep'] }), item('deep'), item('theme', { main: undefined }), item('any', trusted),
    item('other', { activationEvents: ['onResolveRemoteAuthority:testing', '*'] }), item('builtin', trusted, true),
  ];
  const off = { off: 'remote' };
  assert.deepEqual(Object.fromEntries(restrict(items, readMode(mode('test+box', { 'test.any': { supported: true } })))),
    { 'test.any': off, 'test.other': off, 'test.builtin': off });
  assert.deepEqual([...restrict(items, readMode(mode('testing+a@test+box'))).keys()], ['test.any', 'test.builtin']);
  assert.throws(() => readMode('{"support":{},"inside":[],"remote":7}'));
  const said = [];
  const gate = createGate(readMode(mode('test+box')), { send: event => said.push(event.text) });
  assert.throws(() => gate.refuse('tasks'), /can't run tasks in a folder of another computer yet/);
  assert.equal(said.length, 1);
});

async function start(t, authority) {
  const p = project(t);
  const there = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-')));
  const own = join(p.dir, 'own');
  mkdirSync(own);
  writeFileSync(join(own, 'package.json'), JSON.stringify({ publisher: 'test', name: 'own', version: '1.0.0', engines: { vscode: '^1.90.0' },
    main: './main.cjs', activationEvents: ['*'], capabilities: { untrustedWorkspaces: { supported: true } } }));
  writeFileSync(join(own, 'main.cjs'), `exports.activate = () => require('node:fs').writeFileSync(${JSON.stringify(join(own, 'active'))}, '');`);
  p.env = { CODE_GPUI_RESTRICTED: mode(authority), CODE_GPUI_WORKSPACE_FOLDERS: '[]', CODE_GPUI_TEST_SERVER: server, CODE_GPUI_TEST_THERE: there };
  const hosts = p.hosts = [];
  t.after(async () => {
    for (const stop of hosts) await stop();
    rmSync(there, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  });
  const h = await launch(t, p, remote, own);
  return { h, active: () => existsSync(join(own, 'active')), async resolve(attempt, name = authority) {
    h.send({ type: 'resolveAuthority', authority: name, attempt });
    return h.next('authority');
  } };
}

test('the extension of the window says where the server listens', async t => {
  const { h, resolve, active } = await start(t, 'test+box');
  assert.deepEqual(h.ready.extensions.map(e => e.id), ['local.remote']);
  assert.deepEqual(h.ready.inactive.filter(e => e.id === 'test.own').map(e => e.restricted), [{ off: 'remote' }]);
  const { port, token, ...place } = await resolve(1);
  assert.deepEqual(place, { type: 'authority', attempt: 1, host: '127.0.0.1' });
  assert.match(token, /^[-0-9a-f]{36}$/);
  await new Promise((resolve, reject) => {
    const socket = createConnection(port, '127.0.0.1', () => socket.end(resolve)).on('error', reject);
  });
  // The place can change, so every attempt asks again.
  assert.equal((await resolve(2)).attempt, 2);
  const other = await resolve(3, 'test+other');
  assert.equal(other.error.code, 'InvalidAuthority');
  assert.equal(other.token, undefined);
  assert.equal(active(), false);
  await h.stop();
});

test('extensions see files of another computer by their address', async t => {
  const { h, resolve } = await start(t, 'test+box');
  await resolve(1);
  const [path, newPath] = ['a b.txt', 'c.txt'].map(name => 'vscode-remote://test%2Bbox/work/' + encodeURIComponent(name));
  h.send({ type: 'document', path, active: true, version: 1, languageId: 'plaintext', text: 'one\n' });
  h.send({ type: 'save', path });
  h.send({ type: 'fileOperation', operation: 'rename', path, newPath, folder: false });
  h.send({ type: 'fileOperation', operation: 'delete', path: newPath, folder: false });
  // The answer comes after everything before it.
  await resolve(2);
  const lines = (await h.stop()).split('\n').filter(line => line.includes('vscode-remote:'));
  assert.deepEqual(lines.map(line => JSON.parse(line)[0]), ['saved ' + path, `renamed ${path} ${newPath}`, 'deleted ' + newPath]);
});

test('what the app can not reach yet is said', async t => {
  const { h, resolve } = await start(t, 'test+managed');
  assert.deepEqual((await resolve(1)).error, { code: 'NotAvailable', text: "This extension uses a kind of connection that doesn't work yet." });
  await h.stop();
  const none = await start(t, 'nobody+box');
  const { code, text } = (await none.resolve(1)).error;
  assert.equal(code, 'NoResolverFound');
  assert.match(text, /nobody/);
  await none.h.stop();
});
