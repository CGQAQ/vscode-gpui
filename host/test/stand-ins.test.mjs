import assert from 'node:assert/strict';
import { once } from 'node:events';
import { chmodSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { parse } from '../stand-ins/cookie.mjs';
import findUp from '../stand-ins/find-up.mjs';
import findWorkspace from '../stand-ins/find-yarn-workspace-root.cjs';
import minimatch from '../stand-ins/minimatch.mjs';
import { xhr } from '../stand-ins/request-light.mjs';
import which from '../stand-ins/which.mjs';
import whichPM from '../stand-ins/which-pm.mjs';

function folder(t, files) {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), 'code-gpui-test-')));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  for (const [name, text] of Object.entries(files)) {
    mkdirSync(join(dir, name, '..'), { recursive: true });
    writeFileSync(join(dir, name), text);
  }
  return dir;
}

test('files and workspaces are found above a folder', async t => {
  const dir = folder(t, {
    'package.json': '{ "workspaces": { "packages": ["packages/*"] } }', 'yarn.lock': '',
    'packages/a/package.json': '{}', 'other/package.json': '{}',
  });
  assert.equal(await findUp('yarn.lock', { cwd: join(dir, 'packages', 'a') }), join(dir, 'yarn.lock'));
  assert.equal(await findUp('no-such-file.lock', { cwd: dir }), undefined);
  assert.equal(findWorkspace(join(dir, 'packages', 'a')), dir);
  assert.equal(findWorkspace(dir), dir);
  assert.equal(findWorkspace(join(dir, 'other')), null);
});

test('the package manager is known from what it leaves behind', async t => {
  const dir = folder(t, {
    'yarn/node_modules/.yarn-integrity': '', 'npm/node_modules/a/index.js': '',
    'pnpm/node_modules/.modules.yaml': 'hoistPattern:\n  - "*"\npackageManager: pnpm@9.1.0\n',
    'json/node_modules/.modules.yaml': '{\n  "packageManager": "pnpm@10.2.0"\n}', 'none/package.json': '{}',
  });
  const found = Object.fromEntries(await Promise.all(['yarn', 'npm', 'pnpm', 'json', 'none'].map(async name => [name, await whichPM(join(dir, name))])));
  assert.deepEqual(found, {
    yarn: { name: 'yarn' }, npm: { name: 'npm' }, pnpm: { name: 'pnpm', version: '9.1.0' }, json: { name: 'pnpm', version: '10.2.0' }, none: null,
  });
});

test('programs and patterns fit the system', async t => {
  const name = process.platform === 'win32' ? 'tool.cmd' : 'tool', dir = folder(t, { [name]: '' });
  chmodSync(join(dir, name), 0o755);
  const before = process.env.PATH;
  process.env.PATH = dir;
  t.after(() => { process.env.PATH = before; });
  assert.equal((await which('tool')).toLowerCase(), join(dir, name).toLowerCase());
  await assert.rejects(which('no-such-tool'), { code: 'ENOENT' });
  assert.ok(minimatch(join('a', 'node_modules', 'b'), '**/node_modules/**', { dot: true }));
  assert.ok(!minimatch(join('.git', 'b'), '**/b'));
});

test('requests return their answer, and fail with the status', async t => {
  const server = createServer((request, response) => {
    response.statusCode = request.url === '/missing' ? 404 : 200;
    response.end(`${request.method} ${request.headers.agent}`);
  }).listen(0, '127.0.0.1');
  t.after(() => server.close());
  await once(server, 'listening');
  const url = `http://127.0.0.1:${server.address().port}`;
  const answer = await xhr({ url, headers: { agent: 'test' } });
  assert.deepEqual([answer.status, answer.responseText], [200, 'GET test']);
  await assert.rejects(xhr({ url: url + '/missing' }), error => error.status === 404);
  server.close();
  server.closeAllConnections();
  await assert.rejects(xhr({ url }), error => /Unable to connect/.test(error.responseText));
});

test('the first cookie of a name counts', () => {
  assert.deepEqual(parse('a=1; b="x%20y";a=2; c=%; d'), { a: '1', b: 'x y', c: '%' });
  assert.deepEqual(parse(''), {});
});
