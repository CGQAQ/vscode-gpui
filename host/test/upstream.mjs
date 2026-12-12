// Optional network test. Compile and run unchanged MIT Microsoft samples.
// Pin source digests and omit npm installation and lifecycle scripts.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createHash } from 'node:crypto';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { build } from 'esbuild';
import { launch, project } from './helpers.mjs';

const revision = 'ea85cf9019d7d777b666445e6988a712096e0cd9';
const samples = {
  'helloworld-sample': [
    'a840a9953f45dc1339c5a3753693f376494c1919bbab14152dd451f027bae751',
    '4503530001d2809b406bc2d76618d987d21f22273632c960db94738f00ffdf26',
  ],
  'webview-sample': [
    '18312bfbad63b1f33cbe2079dece8b778ff029ee7596e5520d7bd8f65d049032',
    '7089544c78d71c1a33b5e28297f8acf97b614a068b76ad593ebaf02d1a358dc5',
  ],
  'webview-view-sample': [
    'd6834585fc7afc6026f5532adf262d00b4ebe86c2622c16d93656ba9fc0135f3',
    'e1607f48e6eea040896ef6ddad40c3aed136e431f8fd9efa3f2368ca654272bf',
  ],
  'completions-sample': [
    '1bc16658977a5367391729554424b305820425e01c5a8b63989a4475cf765cd0',
    '2a5d614feee89f22a03fc864d5bfb76a48677d938aa288a5a571118e5496425b',
  ],
};
async function compile(dir, name) {
  const root = join(dir, name);
  mkdirSync(join(root, 'src'), { recursive: true });
  for (const [i, file] of ['package.json', 'src/extension.ts'].entries()) {
    const url = `https://raw.githubusercontent.com/microsoft/vscode-extension-samples/${revision}/${name}/${file}`;
    const response = await fetch(url, { signal: AbortSignal.timeout(30000) });
    assert.ok(response.ok, `${url} returned ${response.status}`);
    const data = Buffer.from(await response.arrayBuffer());
    assert.equal(createHash('sha256').update(data).digest('hex'), samples[name][i]);
    writeFileSync(join(root, file), data);
  }
  await build({
    entryPoints: [join(root, 'src/extension.ts')], outfile: join(root, 'out/extension.js'),
    format: 'cjs', platform: 'node', target: 'node24',
  });
  return root;
}

test('Microsoft extension samples – commands, completions and webview host messages', async t => {
  const p = project(t);
  const roots = await Promise.all(Object.keys(samples).map(name => compile(p.dir, name)));
  const h = await launch(t, p, ...roots);
  assert.equal(h.ready.extensions.length, 4);
  h.command('extension.helloWorld');
  assert.equal((await h.next('message')).text, 'Hello World!');
  h.send({ type: 'document', path: p.path, active: true, version: 1, dirty: false,
    languageId: 'plaintext', text: 'console.' });
  h.send({ type: 'complete', path: p.path, version: 1, position: { line: 0, character: 8 } });
  const { items } = await h.next('completions');
  assert.ok(items.some(item => item.insertText === 'Hello World!'));
  assert.ok(items.some(item => item.insertText === 'log'));

  h.command('calicoColors.colorsView.focus');
  const view = await h.next('panel');
  assert.equal(view.viewId, 'calicoColors.colorsView');
  h.send({ type: 'panelFocus', id: view.id });
  h.send({ type: 'blur' });
  h.command('calicoColors.addColor');
  assert.equal((await h.next('reveal')).id, view.id);
  assert.deepEqual((await h.next('postMessage')).message, { type: 'addColor' });
  h.send({ type: 'webviewMessage', id: view.id, message: { type: 'colorSelected', value: 'ff0000' } });
  const edit = await h.next('edit');
  assert.equal(edit.text, '#ff0000console.');
  h.send({ type: 'document', path: p.path, active: false, version: 2, dirty: true,
    languageId: 'plaintext', text: edit.text });
  h.result(edit);
  h.send({ type: 'dispose', id: view.id });

  h.command('catCoding.start');
  const panel = await h.next('panel');
  assert.equal(panel.title, 'Coding Cat');
  assert.match(panel.html, /vscode-resource:\/\/local.*\/media\/main\.js/);
  h.command('catCoding.doRefactor');
  assert.deepEqual((await h.next('postMessage')).message, { command: 'refactor' });
  h.send({ type: 'webviewMessage', id: panel.id, message: { command: 'alert', text: 'Received' } });
  assert.equal((await h.next('error')).text, 'Received');
  h.send({ type: 'dispose', id: panel.id });
  await h.stop();
});
