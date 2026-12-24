import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { fsPath, launch, project } from './helpers.mjs';

function activate(context) {
  const { commands, window, workspace, FileType, FileSystemError, Uri, ViewColumn } = require('vscode');
  const files = { '/pages/a b.css': 'a {}', '/pages/sub/x.txt': 'x', '/other/secret.txt': 'secret' };
  const never = () => { throw FileSystemError.NoPermissions(); };
  let panel;
  context.subscriptions.push(
    workspace.registerFileSystemProvider('memory', {
      onDidChangeFile: () => ({ dispose() {} }), watch: () => ({ dispose() {} }),
      stat: ({ path }) => ({ type: FileType.File, ctime: 0, mtime: 0, size: files[path].length }),
      readFile({ path }) {
        if (!(path in files)) throw FileSystemError.FileNotFound();
        return Buffer.from(files[path]);
      },
      readDirectory: never, createDirectory: never, writeFile: never, delete: never, rename: never,
    }),
    commands.registerCommand('pages.open', options => {
      const folders = (options.folders ?? []).map(folder => Uri.parse(folder));
      panel = window.createWebviewPanel('test', 'Page', ViewColumn.One, { ...options, localResourceRoots: folders });
      panel.webview.html = (options.names ?? ['https://example.com/']).map(name => panel.webview.asWebviewUri(Uri.parse(name)).toString()).join('\n');
    }),
    commands.registerCommand('pages.options', options => { panel.webview.options = options; }),
    window.registerWebviewViewProvider('pages.view', { resolveWebviewView(view, { state }) {
      view.webview.html = JSON.stringify(state ?? null);
    } }),
  );
}

function setup(t) {
  const p = project(t);
  const root = join(p.dir, 'pages');
  mkdirSync(root);
  writeFileSync(join(root, 'package.json'), JSON.stringify({
    name: 'pages', publisher: 'test', main: './extension.cjs', version: '1.0.0', engines: { vscode: '^1.100.0' },
    activationEvents: ['onCommand:pages.open'],
    contributes: { views: { explorer: [{ id: 'pages.view', name: 'Page', type: 'webview' }] } },
  }));
  writeFileSync(join(root, 'extension.cjs'), 'exports.activate = ' + activate.toString());
  return { p, start: () => launch(t, p, root) };
}

const open = (h, options) => h.send({ type: 'command', id: 'pages.open', args: [options] });

test('forms follow scripts, unless the extension says something about them', async t => {
  const { start } = setup(t);
  const h = await start();
  for (const [options, scripts, forms] of [
    [{}, false, false],
    [{ enableScripts: true }, true, true],
    [{ enableScripts: true, enableForms: false }, true, false],
    [{ enableForms: true }, false, true],
  ]) {
    open(h, options);
    const { enableScripts, enableForms, ports } = await h.next('panel');
    assert.deepEqual([enableScripts, enableForms, ports], [scripts, forms, []]);
  }
  h.send({ type: 'command', id: 'pages.options', args: [{ enableScripts: true, portMapping: [
    { webviewPort: 3000, extensionHostPort: 4711 }, { webviewPort: 0, extensionHostPort: 1 }, { webviewPort: 1, extensionHostPort: 70000 },
  ] }] });
  const { enableScripts, enableForms, ports } = await h.next('panel');
  assert.deepEqual([enableScripts, enableForms, ports], [true, true, [[3000, 4711]]]);
  await h.stop();
});

test('a page gets files of a file system of an extension, but only from its roots', async t => {
  const { start } = setup(t);
  const h = await start();
  const names = ['memory://some%20where/pages/a%20b.css?v=1', 'memory://some%20where/other/secret.txt', 'https://example.com/a.css'];
  open(h, { folders: ['memory://some%20where/pages'], names });
  const { id, html, roots, folders } = await h.next('panel');
  assert.deepEqual([roots, folders], [[], ['memory://some%20where/pages']]);
  const [css, secret, web] = html.split('\n');
  assert.equal(web, 'https://example.com/a.css');
  assert.match(css, /\/\.gpui-fs\/memory\/some%2520where\/pages\/a%20b\.css\?v%3D1$/);
  const ask = async url => {
    h.send({ type: 'webviewFile', id, request: 7, url });
    const { request, data } = await h.next('webviewFile');
    assert.equal(request, 7);
    return data && Buffer.from(data, 'base64').toString();
  };
  assert.equal(await ask(css), 'a {}');
  assert.equal(await ask(css.replace('a%20b.css', 'sub/x.txt')), 'x');
  assert.equal(await ask(secret), undefined);
  assert.equal(await ask(css.replace('a%20b.css', 'missing.css')), undefined);
  assert.equal(await ask(css.replace('a%20b.css', '%2e%2e/other/secret.txt')), undefined);
  assert.equal(await ask(css.replace('.gpui-fs', 'other')), undefined);
  h.send({ type: 'dispose', id });
  assert.equal(await ask(css), undefined);
  await h.stop();
});

test('the page of a view has its state again after the next start', async t => {
  const { p, start } = setup(t);
  const view = async h => {
    open(h, {});
    await h.next('panel');
    h.send({ type: 'command', id: 'pages.view.focus', args: [] });
    return h.next('panel');
  };
  const h = await start();
  const first = await view(h);
  assert.deepEqual([first.viewId, first.state, first.html], ['pages.view', undefined, 'null']);
  h.send({ type: 'webviewState', id: first.id, state: '{"at":1}' });
  h.send({ type: 'webviewState', id: first.id, state: '{"at":2}' });
  await h.stop();
  const again = await start();
  const second = await view(again);
  assert.deepEqual([second.state, second.html], ['{"at":2}', '{"at":2}']);
  again.send({ type: 'webviewState', id: second.id, state: null });
  await again.stop();
  const last = await start();
  assert.equal((await view(last)).state, undefined);
  await last.stop();
  assert.equal(fsPath(p.root), p.root);
});
