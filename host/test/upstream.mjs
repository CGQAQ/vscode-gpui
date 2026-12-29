// Optional network test. Compile and run unchanged MIT Microsoft samples.
// Pin source digests and omit npm installation and lifecycle scripts.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { build } from 'esbuild';
import { launch, project } from './helpers.mjs';

const revision = 'ea85cf9019d7d777b666445e6988a712096e0cd9';
const archive = '.cache/vscode-extension-samples-' + revision.slice(0, 7) + '.tgz';
const archiveHash = '75ab6e2b94f9f0490d662935c2d2092dd31749e9562dd5cb8d859b21dc235019';
const samples = {
  'helloworld-web-sample': [
    '63b245b291820bd23e50831fe9ef89108418592f934457529af915dfa65f4fc9',
    'f3c4d77d3b4e71b01f465fe4d8ca01946213c0e24e996d93282c25caac11df6e',
  ],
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
  const web = name === 'helloworld-web-sample';
  const src = web ? 'src/web' : 'src';
  mkdirSync(join(root, src), { recursive: true });
  for (const [i, file] of ['package.json', src + '/extension.ts'].entries()) {
    const data = execFileSync('tar', ['-xOf', archive, 'vscode-extension-samples-' + revision + '/' + name + '/' + file]);
    assert.equal(createHash('sha256').update(data).digest('hex'), samples[name][i]);
    writeFileSync(join(root, file), data);
  }
  await build({
    entryPoints: [join(root, src, 'extension.ts')], outfile: join(root, web ? 'dist/web/extension.js' : 'out/extension.js'),
    format: 'cjs', platform: web ? 'browser' : 'node', target: web ? 'es2022' : 'node24',
  });
  return root;
}

test('Microsoft extension samples – commands, completions and webview host messages', async t => {
  if (!existsSync(archive)) {
    const response = await fetch('https://codeload.github.com/microsoft/vscode-extension-samples/tar.gz/' + revision,
      { signal: AbortSignal.timeout(60000) });
    assert.ok(response.ok, 'Samples archive returned ' + response.status);
    const data = Buffer.from(await response.arrayBuffer());
    assert.equal(createHash('sha256').update(data).digest('hex'), archiveHash);
    mkdirSync('.cache', { recursive: true });
    writeFileSync(archive, data);
  }
  assert.equal(createHash('sha256').update(readFileSync(archive)).digest('hex'), archiveHash);
  const p = project(t);
  const roots = await Promise.all(Object.keys(samples).map(name => compile(p.dir, name)));
  const h = await launch(t, p, ...roots);
  assert.equal(h.ready.extensions.length, 5);
  h.command('helloworld-web-sample.helloWorld');
  assert.match((await h.next('message')).text, /Hello World from helloworld-web-sample/);
  h.command('extension.helloWorld');
  assert.equal((await h.next('message')).text, 'Hello World!');
  h.send({ type: 'document', path: p.path, active: true, version: 1, dirty: false,
    languageId: 'plaintext', text: 'console.' });
  h.send({ type: 'complete', session: 1, path: p.path, version: 1, position: { line: 0, character: 8 } });
  const { items } = await h.next('completions');
  assert.ok(items.some(item => item.label === 'Hello World!'));
  assert.ok(items.some(item => item.label === 'log'));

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
  assert.match(panel.html, process.platform !== 'darwin'
    ? /https:\/\/vscode-resource\.local\/.*\/media\/main\.js/
    : /vscode-resource:\/\/local\/.*\/media\/main\.js/);
  h.command('catCoding.doRefactor');
  assert.deepEqual((await h.next('postMessage')).message, { command: 'refactor' });
  h.send({ type: 'webviewMessage', id: panel.id, message: { command: 'alert', text: 'Received' } });
  assert.equal((await h.next('error')).text, 'Received');
  h.send({ type: 'dispose', id: panel.id });
  await h.stop();
});
