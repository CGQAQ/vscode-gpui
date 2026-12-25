// A window with a folder of another computer and extensions on both sides.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { buildServer } from '../build-server.mjs';
import { launch, project } from './helpers.mjs';

const server = await buildServer();
const fixture = join(import.meta.dirname, 'remote-fixture');
const authority = 'test+box';
/** An address as VS Code writes it. */
const address = path => `vscode-remote://test%2Bbox${pathToFileURL(path).pathname.replace(/^\/([A-Z]):/, (_, drive) => `/${drive.toLowerCase()}%3A`)}`;

const code = `const vscode = require('vscode');
const { workspace, window, commands, languages, Uri } = vscode;
exports.activate = context => {
  const name = context.extension.id, say = value => window.showInformationMessage(JSON.stringify(value));
  const run = (id, call) => context.subscriptions.push(commands.registerCommand(name + '.' + id, call));
  const root = workspace.workspaceFolders[0].uri;
  run('where', () => say([process.env.CODE_GPUI_SIDE ?? 'here', vscode.env.remoteName, context.extension.extensionKind, context.extensionUri.scheme, root.scheme]));
  run('read', async () => say(Buffer.from(await workspace.fs.readFile(Uri.joinPath(root, 'side.txt'))).toString()));
  run('open', async () => {
    const doc = await workspace.openTextDocument(Uri.joinPath(root, 'side.txt'));
    say([doc.uri.scheme, doc.getText(), workspace.textDocuments.length]);
  });
  run('both', async () => say(await commands.executeCommand((name === 'test.far' ? 'test.near' : 'test.far') + '.answer', { from: root })));
  run('answer', ({ from }) => name + ' has heard ' + from.scheme);
  run('move', () => workspace.fs.rename(Uri.joinPath(root, 'side.txt'), Uri.joinPath(root, 'moved.txt')));
  run('task', () => vscode.tasks.executeTask(new vscode.Task({ type: 'x' }, vscode.TaskScope.Workspace, 'x', 'x', new vscode.ShellExecution('x'))).then(() => {}, error => say(error.message)));
  const seen = () => { const box = workspace.getConfiguration('box'); return [box.get('one'), box.get('two'), box.get('machine')]; };
  run('settings', () => say(seen()));
  run('page', () => {
    const page = window.createWebviewPanel('x', 'Page', 1, { enableScripts: true });
    const at = page.webview.asWebviewUri(Uri.joinPath(context.extensionUri, 'main.js'));
    page.webview.html = '<meta content="' + page.webview.cspSource + '"><script src="' + at + '"></script>';
    page.webview.postMessage({ at: String(at) });
  });
  run('kinds', () => say(workspace.getConfiguration('remote').get('extensionKind')));
  run('write', () => workspace.getConfiguration('box').update('one', 'written').then(() => say(seen())));
  run('models', async () => say([await vscode.lm.selectChatModels(), vscode.lm.tools.length]));
  languages.registerHoverProvider('plaintext', { provideHover: (doc, at) => new vscode.Hover(name + ' ' + doc.lineAt(at).text) });
};`;

test('extensions of both sides work together', async t => {
  const there = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-'))), files = join(there, 'files');
  const p = project(t);
  t.after(async () => {
    for (const stop of p.hosts) await stop();
    rmSync(there, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  });
  const install = (dir, name, more) => {
    mkdirSync(dir, { recursive: true });
    const commands = ['where', 'read', 'open', 'both', 'answer', 'move', 'task', 'models', 'settings', 'write', 'kinds', 'page'].map(id => ({ command: `test.${name}.${id}`, title: id }));
    writeFileSync(join(dir, 'package.json'), JSON.stringify({ publisher: 'test', name, version: '1.0.0', engines: { vscode: '^1.90.0' }, main: './main.js',
      activationEvents: ['onLanguage:plaintext'], contributes: { commands, ...name === 'far' && { configuration: { properties: {
        'box.one': { type: 'string', default: 'usual' }, 'box.two': { type: 'string', default: 'usual' }, 'box.machine': { type: 'string', default: 'usual', scope: 'machine' } } } } }, ...more }));
    writeFileSync(join(dir, 'main.js'), code);
  };
  const far = join(there, 'far'), copy = join(p.dir, 'copy'), near = join(p.dir, 'near');
  install(far, 'far');
  install(copy, 'far');
  writeFileSync(join(copy, 'main.js'), 'throw new Error("This runs on the wrong side.")');
  install(near, 'near', { extensionKind: ['ui'] });
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: '[]', CODE_GPUI_TEST_SERVER: server, CODE_GPUI_TEST_THERE: there, CODE_GPUI_RESTRICTED: JSON.stringify({
    support: {}, inside: [], remote: authority, granted: true, folder: { uri: address(files), name: 'files' },
    far: { first: 2, extensions: [{ location: address(far), builtin: false }] } }) };
  const put = (dir, value) => {
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, 'settings.json'), value);
  };
  put(join(files, '.vscode'), '{\n  // Only here.\n  "box.one": "folder", "box.machine": "folder"\n}\n');
  put(join(there, 'server/data/Machine'), '{ "box.two": "machine", "box.machine": "machine" }');
  put(join(p.dir, 'state'), '{ "box.one": "user", "box.two": "user", "box.machine": "user" }');
  const h = await launch(t, p, fixture, near, copy);
  assert.deepEqual(h.ready.extensions.map(({ id, far }) => [id, far]), [['local.remote', undefined], ['test.near', undefined], ['test.far', { builtin: false }]]);
  const ask = id => { h.command(id); return h.message(); };
  // Whoever is early waits for the connection. This host has just started again,
  // and nobody has asked it where the server is.
  h.command('test.far.where');
  h.send({ type: 'there', version: '1.150.0', commit: 'c1c08d4' });
  assert.deepEqual(await h.message(), ['there', 'test', 2, 'file', 'file']);
  assert.deepEqual(await ask('test.near.where'), ['here', 'test', 1, 'file', 'vscode-remote']);
  for (const side of ['near', 'far']) assert.equal(await ask(`test.${side}.read`), 'there\n');
  assert.equal(await ask('test.far.both'), 'test.near has heard vscode-remote');
  assert.equal(await ask('test.near.both'), 'test.far has heard file');
  assert.deepEqual(await ask('test.near.open'), ['vscode-remote', 'there\n', 1]);
  assert.deepEqual(await ask('test.far.open'), ['file', 'there\n', 1]);

  // The window shows the file. It stays the same document.
  const path = address(join(files, 'side.txt'));
  h.send({ type: 'document', path, active: true, version: 1, languageId: 'plaintext', text: 'there\n', anchor: { line: 0, character: 0 }, activePosition: { line: 0, character: 0 } });
  h.send({ type: 'language', feature: 'hover', path, version: 1, session: 1, position: { line: 0, character: 1 } });
  const hover = JSON.stringify(await h.next('lookup'));
  assert.match(hover, /test\.near there/);
  assert.match(hover, /test\.far there/);

  // The files of a page are where its extension is.
  h.command('test.far.page');
  const { id, html, folders } = await h.next('panel');
  const [, csp, source] = /content="(.*)"><script src="(.*)"/.exec(html);
  assert.ok(source.startsWith(csp.replace("'self' ", '').replace(/:$/, '://')), html);
  assert.ok(folders.some(folder => folder.toLowerCase() === address(far).toLowerCase()), folders.join());
  assert.equal((await h.next('postMessage')).message.at, source);
  h.send({ type: 'webviewFile', id, request: 1, url: source });
  assert.equal(Buffer.from((await h.next('webviewFile')).data, 'base64').toString(), code);

  // Nothing of these may start on the wrong side.
  for (const side of ['near', 'far']) {
    h.command(`test.${side}.task`);
    assert.match((await h.told()).text, /can't run tasks in a folder of another computer yet/);
    assert.match(await h.message(), /can't run tasks/);
  }
  assert.deepEqual(await ask('test.far.models'), [[], 0]);

  for (const side of ['near', 'far']) assert.deepEqual(await ask(`test.${side}.kinds`), { 'pub.name': ['ui'] });

  // The folder comes before the computer, and that one before the user.
  for (const side of ['near', 'far']) assert.deepEqual(await ask(`test.${side}.settings`), ['folder', 'machine', 'machine']);
  assert.deepEqual(await ask('test.far.write'), ['written', 'machine', 'machine']);
  assert.equal(readFileSync(join(files, '.vscode/settings.json'), 'utf8'), '{\n  // Only here.\n  "box.one": "written", "box.machine": "folder"\n}\n');

  h.command('test.near.move');
  assert.deepEqual(await h.next('movedThere'), { type: 'movedThere', path, newPath: address(join(files, 'moved.txt')) });
  assert.equal(readFileSync(join(files, 'moved.txt'), 'utf8'), 'there\n');
  await h.stop();
});
