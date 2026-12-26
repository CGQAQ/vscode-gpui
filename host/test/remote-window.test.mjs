// Extensions of a window that has a folder of another computer.
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { createConnection } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { buildServer } from '../build-server.mjs';
import { createGate, readMode } from '../src/restricted.mjs';
import { launch, project } from './helpers.mjs';
import { link } from './remote-link.mjs';

const server = await buildServer();
const remote = resolve(import.meta.dirname, 'remote-fixture');
const mode = (authority, support = {}) => JSON.stringify({ support, inside: [], remote: authority });

test('nobody runs programs of this computer for the other one', () => {
  assert.throws(() => readMode('{"support":{},"inside":[],"remote":7}'));
  const said = [];
  const gate = createGate(readMode(mode('test+box')), { send: event => said.push(event.text) });
  assert.throws(() => gate.refuse('browser'), /in a folder of another computer yet/);
  // These only wait for trust.
  assert.throws(() => gate.refuse('tasks'), /can't run tasks in Restricted Mode/);
  assert.throws(() => gate.refuse('debug'), /can't start debugging in Restricted Mode/);
  assert.throws(() => gate.refuse('notebooks'), /can't open notebooks in Restricted Mode/);
  assert.equal(said.length, 4);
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
  return { h, there, active: () => existsSync(join(own, 'active')), async resolve(attempt, name = authority) {
    h.send({ type: 'resolveAuthority', authority: name, attempt });
    return h.next('authority');
  } };
}

test('the extension of the window says where the server listens', async t => {
  const { h, resolve, active } = await start(t, 'test+box');
  assert.deepEqual(h.ready.extensions.map(e => e.id), ['local.remote']);
  assert.deepEqual(h.ready.inactive.filter(e => e.id === 'test.own').map(e => e.restricted), [{ off: 'remote' }]);
  const { port, token, ...place } = await resolve(1);
  // The extension knows a better name than its manifest.
  assert.equal((await h.next('authorityName')).name, 'Test');
  assert.equal((await h.next('authorityName')).name, 'Test: box');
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

test('an extension can carry the connection itself', async t => {
  const { h, there, resolve } = await start(t, 'test+managed');
  const c = await link(async attempt => {
    const { pipe, token } = await resolve(attempt);
    assert.match(pipe, /code-gpui-/);
    return { pipe, token };
  }, 'test+managed');
  t.after(c.end);
  // Much more than a pipe takes at once.
  const path = join(there, 'files/large.txt'), bytes = Buffer.alloc(5e6, 'some text\n');
  await c.ask('write', path, {}, bytes);
  assert.ok(readFileSync(path).equals(bytes));
  assert.equal((await c.ask('read', path, { limit: 1e7 })).text.length, bytes.length);
  for (const [at, count, text] of [[5, 9, 'text\nsome'], [-5, 100, 'text\n'], [4_999_998, 9, 't\n'], [5e6, 1, ''], [-6e6, 4, 'some']]) {
    const part = await c.ask('part', path, { at, count });
    assert.deepEqual([part.text, part.size], [text, 5e6], `${at}`);
  }
  await assert.rejects(c.ask('part', join(there, 'files'), { at: 0, count: 1 }));
  await assert.rejects(c.ask('part', path + '.none', { at: 0, count: 1 }));
  // Another way to the same computer doesn't cut the first one.
  await resolve(7);
  const late = AbortSignal.timeout(5000), lost = new Promise((_, reject) => { late.onabort = () => reject(new Error('Nobody answers.')); });
  assert.equal((await Promise.race([lost, c.ask('read', path, { limit: 1e7 })])).text.length, bytes.length);
  await c.end();
  await h.stop();
});

test('the menu of the status bar starts with this computer', async t => {
  const { h, resolve } = await start(t, 'test+box');
  await resolve(1);
  const names = ({ remote }) => remote.map(({ title, category }) => `${category}: ${title}`);
  assert.deepEqual(names(await h.next('menus')), ['Test: Connect to Another Box', 'Elsewhere: First']);
  h.send({ type: 'conditions', values: { remoteName: 'test' } });
  assert.deepEqual(names(await h.next('menus')), ['Test: Connect to Another Box', 'Elsewhere: First', 'Elsewhere: First']);
  await h.stop();
});

test('why nobody finds the computer is said', async t => {
  for (const [name, handled] of [['test+off'], ['test+told', true]]) {
    const { h, resolve } = await start(t, name);
    const error = { code: 'NotAvailable', text: 'The box is off.', ...handled && { handled } };
    assert.deepEqual((await resolve(1)).error, error);
    await h.stop();
  }
  const none = await start(t, 'nobody+box');
  const { code, text } = (await none.resolve(1)).error;
  assert.equal(code, 'NoResolverFound');
  assert.match(text, /nobody/);
  await none.h.stop();
});
