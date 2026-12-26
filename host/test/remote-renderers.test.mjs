// Outputs of notebooks that extensions of another computer draw.
import assert from 'node:assert/strict';
import { cpSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { buildServer } from '../build-server.mjs';
import { launch, project } from './helpers.mjs';

const server = await buildServer();
const address = path => `vscode-remote://test%2Bbox${pathToFileURL(path).pathname.replace(/^\/([A-Z]):/, (_, drive) => `/${drive.toLowerCase()}%3A`)}`;
const names = ['notebook-renderer-fixture', 'notebook-renderer-inheritance'];

test('a page gets the files of the extensions that draw its output, and no others', async t => {
  const there = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-'))), files = join(there, 'files');
  const p = project(t);
  t.after(async () => {
    for (const stop of p.hosts) await stop();
    rmSync(there, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  });
  mkdirSync(files);
  const from = name => join(import.meta.dirname, name), installed = name => join(there, 'extensions', name);
  // This computer has nothing but the manifests.
  const copies = names.map(name => {
    cpSync(from(name), installed(name), { recursive: true });
    const copy = join(p.dir, 'copies', name);
    mkdirSync(copy, { recursive: true });
    cpSync(join(from(name), 'package.json'), join(copy, 'package.json'));
    return copy;
  });
  const [charts, metrics] = names.map(installed);
  writeFileSync(join(there, 'extensions/secret.txt'), 'secret');
  writeFileSync(join(charts, 'more.mjs'), 'export const more = 1;');
  const path = join(files, 'metrics.gpchart');
  writeFileSync(path, '["application/vnd.test.chart", "application/vnd.test.optional", "text/plain"]');
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: '[]', CODE_GPUI_TEST_SERVER: server, CODE_GPUI_TEST_THERE: there, CODE_GPUI_RESTRICTED: JSON.stringify({
    support: {}, inside: [], remote: 'test+box', granted: true, folder: { uri: address(files), name: 'files' },
    far: { first: 1, extensions: [charts, metrics].map(dir => ({ location: address(dir), builtin: false })) } }) };
  const h = await launch(t, p, from('remote-fixture'), ...copies);
  h.send({ type: 'there', version: '1.150.0', commit: 'c1c08d4' });
  h.send({ type: 'notebook', op: 'open', path: address(path) });
  const { event: { id, cells: [{ previews }] } } = await h.next('notebook');
  const { token, modules, preloads } = previews[0].renderer;

  // Modules and scripts have addresses that lead to that computer.
  const src = new Map(modules.map(({ id, src }) => [id, src]));
  const file = name => src.get('test.chart').replace(/[^/]*$/, name);
  assert.match(src.get('test.chart'), /\/\.gpui-fs\/vscode-remote\/test%252[Bb]box\/.*notebook-renderer-fixture\/chart\.mjs$/);
  for (const { root, src } of [...modules, ...preloads]) assert.ok(root.endsWith('/') && src.startsWith(root), src);
  assert.ok(!src.has('test.outside'));
  const scripts = preloads.map(({ src }) => src.replace(/.*\//, ''));
  assert.ok(scripts.includes('static.mjs'), scripts.join());
  assert.ok(!scripts.includes('notebook.test.mjs'), scripts.join());

  let last = 0;
  const ask = async (output, url) => {
    h.send({ type: 'webviewFile', output, request: ++last, url });
    const { request, data } = await h.next('webviewFile');
    assert.equal(request, last);
    return data && Buffer.from(data, 'base64').toString();
  };
  assert.equal(await ask(token, src.get('test.chart')), readFileSync(join(charts, 'chart.mjs'), 'utf8'));
  assert.equal(await ask(token, src.get('test.decorator')), readFileSync(join(metrics, 'decorate.mjs'), 'utf8'));
  const more = file('more.mjs');
  // Several pages ask at once.
  h.send({ type: 'webviewFile', output: token, request: -1, url: more });
  h.send({ type: 'webviewFile', output: token, request: -2, url: more });
  for (let left = 2; left; left--) assert.equal(Buffer.from((await h.next('webviewFile')).data, 'base64').toString(), 'export const more = 1;');
  // A new version of a file counts, also with the same size.
  writeFileSync(join(charts, 'more.mjs'), 'export const more = 2;');
  utimesSync(join(charts, 'more.mjs'), new Date(), new Date(Date.now() + 5000));
  assert.equal(await ask(token, more), 'export const more = 2;');

  const folder = src.get('test.chart').replace(/notebook-renderer-fixture\/.*/, '');
  for (const url of [
    file('missing.mjs'), folder + 'secret.txt', file('../secret.txt'), file('%2e%2e/secret.txt'),
    file(''), folder.replace(/extensions\/$/, 'files/metrics.gpchart'),
  ]) assert.equal(await ask(token, url), undefined, url);
  assert.equal(await ask('nobody', more), undefined);
  // An output that is gone gets nothing more.
  h.send({ type: 'notebook', id, op: 'rendererFailed', token });
  assert.equal(await ask(token, more), undefined);
  assert.equal(await ask(previews[1].renderer.token, more), 'export const more = 2;');
  await h.stop();
});
