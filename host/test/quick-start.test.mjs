import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';

const run = (code, env) => JSON.parse(execFileSync(process.execPath, ['--input-type=commonjs', '-e', code],
  { cwd: join(import.meta.dirname, '../dist'), env: { ...process.env, ...env }, encoding: 'utf8' }));

test('the network client loads with the first request', () => {
  const [early, same, answer, late] = run(`
    const client = () => Object.keys(require.cache).some(file => /[\\\\/]undici[\\\\/]/.test(file));
    const library = require('./proxy-agent.cjs');
    const early = client(), same = require('@vscode/proxy-agent') === library;
    const Socket = library.createWebSocketPatch({
      isWebSocketPatchEnabled: () => true, getProxySupport: () => 'override',
      addCertificatesV1: () => false, addCertificatesV2: () => false,
    }, function (_url, init) { this.answer = init.dispatcher.constructor.name; }, async () => undefined);
    const { answer } = new Socket('wss://example.invalid');
    console.log(JSON.stringify([early, same, answer, client()]));
  `);
  assert.deepEqual([early, same, answer, late], [false, true, 'ProxyDispatcher', true]);
});

test('programs of extensions do not inherit the folder for compiled code', t => {
  const folder = mkdtempSync(join(tmpdir(), 'code-cache-'));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  const [own, next] = run(`
    import(${JSON.stringify(new URL('../src/code-cache.mjs', import.meta.url).href)}).then(({ hostEnvironment }) =>
      console.log(JSON.stringify([process.env.NODE_COMPILE_CACHE ?? null, hostEnvironment().NODE_COMPILE_CACHE])));
  `, { NODE_COMPILE_CACHE: folder });
  assert.deepEqual([own, next], [null, folder]);
  assert.ok(readdirSync(folder).length > 0);
});
