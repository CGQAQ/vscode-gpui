// Files of another computer that are dropped into a text, for extensions on
// both sides.
import assert from 'node:assert/strict';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, truncateSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { setTimeout as delay } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import { buildServer } from '../build-server.mjs';
import { launch, project } from './helpers.mjs';

const server = await buildServer();
const address = path => `vscode-remote://test%2Bbox${pathToFileURL(path).pathname.replace(/^\/([A-Z]):/, (_, drive) => `/${drive.toLowerCase()}%3A`)}`;
const from = name => join(import.meta.dirname, name);
const at = character => ({ line: 0, character });

test('Markdown there links to files, and copies pictures of this computer', async t => {
  const there = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-'))), files = join(there, 'files');
  const p = project(t);
  t.after(async () => {
    for (const stop of p.hosts) await stop();
    rmSync(there, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  });
  mkdirSync(join(files, 'deep'), { recursive: true });
  writeFileSync(join(files, 'deep/plan b.txt'), '');
  const picture = join(p.dir, 'sun.png');
  writeFileSync(picture, Buffer.from([128, 0, 255]));
  // A server of VS Code brings an extension with this name along.
  const markdown = from('../dist/markdown');
  p.env = { CODE_GPUI_BUILTIN_MARKDOWN: '1', CODE_GPUI_WORKSPACE_FOLDERS: '[]', CODE_GPUI_TEST_SERVER: server, CODE_GPUI_TEST_THERE: there, CODE_GPUI_RESTRICTED: JSON.stringify({
    support: {}, inside: [], remote: 'test+box', granted: true, folder: { uri: address(files), name: 'files' }, far: { first: 1, extensions: [{ location: address(markdown), builtin: true }] } }) };
  const h = await launch(t, p, from('remote-fixture'), markdown);
  h.send({ type: 'there', version: '1.150.0', commit: 'c1c08d4' });
  const path = address(join(files, 'a.md'));
  h.send({ type: 'document', path, languageId: 'markdown', version: 1, text: 'x', activePosition: at(0), anchor: at(0), active: true, dirty: false });
  const drop = { type: 'dropFiles', path, version: 1, position: at(1) };
  h.send({ ...drop, paths: [address(join(files, 'deep/plan b.txt'))] });
  const link = await h.next('edit');
  assert.deepEqual([link.path, link.text], [path, 'x[text](<deep/plan b.txt>)']);
  h.result(link);
  h.send({ ...drop, paths: [picture] });
  const image = await h.next('edit');
  assert.equal(image.text, 'x![alt text](sun.png)');
  h.result(image);
  const copy = join(files, 'sun.png');
  for (let i = 0; i < 100 && !(existsSync(copy) && readFileSync(copy).length); i++) await delay(50);
  assert.deepEqual([...readFileSync(copy)], [128, 0, 255]);
  // A pasted address and a picture work in the same way.
  const paste = { type: 'automaticPaste', path, version: 1, builtin: true, preferences: [] };
  const word = { anchor: at(0), activePosition: at(1) };
  h.send({ type: 'document', path, languageId: 'markdown', version: 1, text: 'x', ...word, active: true, dirty: false });
  h.send({ ...paste, ...word, text: 'https://example.com/page' });
  const address_ = await h.next('edit');
  assert.equal(address_.text, '[x](https://example.com/page)');
  h.result(address_);
  await h.stop();
});

for (const side of ['here', 'there']) test(`an extension ${side} gets the files that are dropped, with their bytes`, async t => {
  const there = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-'))), files = join(there, 'files');
  const p = project(t), far = side === 'there';
  t.after(async () => {
    for (const stop of p.hosts) await stop();
    rmSync(there, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  });
  mkdirSync(join(files, 'deep'), { recursive: true });
  const installed = join(there, 'extensions/drop'), own = join(p.dir, 'drop');
  for (const copy of [installed, own]) cpSync(from('drop-fixture'), copy, { recursive: true });
  // Only such an extension runs on this side of a remote window.
  writeFileSync(join(own, 'package.json'), JSON.stringify({ ...JSON.parse(readFileSync(join(own, 'package.json'))), extensionKind: far ? ['workspace'] : ['ui'] }));
  const first = join(files, 'first #1.png'), moon = join(files, 'deep', 'moon.png'), large = join(files, 'large.png'), near = join(p.dir, 'near.png');
  writeFileSync(first, Buffer.from([128, 0, 255]));
  writeFileSync(moon, Buffer.from([129, 0, 255]));
  writeFileSync(near, Buffer.from([130, 0, 255]));
  writeFileSync(large, '');
  truncateSync(large, 16 * 1024 * 1024 + 1);
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: '[]', CODE_GPUI_TEST_SERVER: server, CODE_GPUI_TEST_THERE: there, CODE_GPUI_RESTRICTED: JSON.stringify({
    support: {}, inside: [], remote: 'test+box', granted: true, folder: { uri: address(files), name: 'files' },
    far: { first: far ? 1 : 2, extensions: far ? [{ location: address(installed), builtin: false }] : [] } }) };
  const h = await launch(t, p, from('remote-fixture'), own);
  h.send({ type: 'there', version: '1.150.0', commit: 'c1c08d4' });
  const path = address(join(files, 'a.js'));
  const doc = { type: 'document', path, languageId: 'javascript', version: 1, text: 'x', activePosition: at(0), anchor: at(0), active: true, dirty: false };
  h.send(doc);
  const drop = { type: 'dropFiles', path, version: 1, position: at(1) };
  async function text(paths, kind) {
    h.send({ ...drop, paths, preferences: kind && ['uri.path.' + kind] });
    const edit = await h.next('edit');
    assert.equal(edit.path, path);
    h.result(edit);
    return edit.text;
  }
  // One from the other computer, and one from here.
  assert.equal(await text([address(first), address(moon)]), '// dropped\nx[1] first #1.png:128,moon.png:129');
  if (!far) assert.equal(await text([address(first), near]), '// dropped\nx[1] first #1.png:128,near.png:130');
  assert.equal(await text([address(first), address(moon)], 'relative'), 'xfirst #1.png deep/moon.png');
  assert.equal(await text([address(moon), near], 'relative'), 'xdeep/moon.png');
  assert.equal(await text([address(moon), near], 'absolute'), `x${address(moon)} ${near}`);
  // Paths are left when there is too much to read.
  assert.equal(await text([address(large)]), 'xlarge.png');
  assert.match((await h.next('message')).text, /16 MiB/);
  await h.stop(/Error: Transferred files exceed 16 MiB/);
});
