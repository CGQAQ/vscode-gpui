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
  run('debug', () => vscode.debug.startDebugging(undefined, { type: 'x', name: 'x', request: 'launch' }).then(say, error => say(error.message)));
  const seen = () => { const box = workspace.getConfiguration('box'); return [box.get('one'), box.get('two'), box.get('machine')]; };
  run('settings', () => say(seen()));
  run('proxy', () => say(['proxy', 'noProxy'].map(key => workspace.getConfiguration('http').get(key))));
  run('page', () => {
    const page = window.createWebviewPanel('x', 'Page', 1, { enableScripts: true });
    const at = page.webview.asWebviewUri(Uri.joinPath(context.extensionUri, 'main.js'));
    page.webview.html = '<meta content="' + page.webview.cspSource + '"><script src="' + at + '"></script>';
    page.webview.postMessage({ at: String(at) });
  });
  run('terminal', () => {
    const variables = context.environmentVariableCollection;
    variables.description = 'For tests';
    variables.prepend('BOX_' + name.slice(5).toUpperCase(), 'one');
    window.onDidOpenTerminal(term => say(['open', term.name, term.creationOptions.cwd?.scheme]));
    window.onDidCloseTerminal(term => say(['close', term.name, term.exitStatus.code]));
    window.onDidStartTerminalShellExecution(({ execution }) => say([execution.commandLine.value, execution.cwd?.path]));
    const term = window.createTerminal({ name, cwd: root, shellPath: '/bin/there', shellArgs: ['-x'], env: { ONE: '1', TWO: null } });
    term.sendText('hello');
    try { term.shellIntegration?.executeCommand('x'); } catch (error) { say(error.message); }
  });
  run('wrong', () => window.createTerminal({ name: 'wrong', cwd: Uri.file(name === 'test.far' ? '/tmp' : __dirname) }));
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
    const commands = ['where', 'read', 'open', 'both', 'answer', 'move', 'debug', 'models', 'settings', 'write', 'kinds', 'page', 'terminal', 'wrong'].map(id => ({ command: `test.${name}.${id}`, title: id }));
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
  put(join(there, 'server/data/Machine'), '{ "box.two": "machine", "box.machine": "machine", "http.useLocalProxyConfiguration": false, "http.proxy": "http://there.test:1", "http.proxyKerberosServicePrincipal": "there" }');
  put(join(p.dir, 'state'), '{ "box.one": "user", "box.two": "user", "box.machine": "user", "http.proxy": "http://here.test:1", "http.noProxy": ["here.test"] }');
  const h = await launch(t, p, fixture, near, copy);
  assert.deepEqual(h.ready.extensions.map(({ id, far }) => [id, far]), [['local.remote', undefined], ['test.near', undefined], ['test.far', { builtin: false }]]);
  const ask = id => { h.command(id); return h.message(); };
  // Nobody is there yet, and a command of this side doesn't need anybody.
  assert.deepEqual(await ask('test.near.where'), ['here', 'test', 1, 'file', 'vscode-remote']);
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

  // Both can ask for a debugger, and nothing starts without the user.
  for (const side of ['near', 'far']) {
    h.command(`test.${side}.debug`);
    const pick = await h.next('pick');
    assert.deepEqual([pick.title, pick.items.map(({ label }) => label)], ['Run and Debug', ['x']]);
    h.result(pick, null, false);
    assert.equal(await h.message(), false);
  }
  assert.deepEqual(await ask('test.far.models'), [[], 0]);

  // The window opens the terminals of both sides over there.
  const root = address(files), heard = async count => {
    const all = [];
    while (all.length < count) all.push(JSON.stringify(await h.message()));
    return all.sort();
  };
  const terminal = async () => (await h.next('terminal')).event;
  for (const side of ['near', 'far']) {
    h.command(`test.${side}.terminal`);
    const open = await terminal();
    assert.deepEqual([open.op, open.name, open.cwd, open.shell, open.args, open.env, open.strict], ['open', 'test.' + side, root, '/bin/there', ['-x'], { ONE: '1', TWO: null }, false]);
    assert.deepEqual(await terminal(), { id: open.id, op: 'input', text: 'hello\r' });
    const { folders: [{ changes, raw }] } = await h.next('terminalEnvironment');
    assert.deepEqual(changes.at(-1), { extension: 'test.' + side, variable: 'BOX_' + side.toUpperCase(), value: 'one', kind: 3, create: true, scripts: false });
    assert.deepEqual(raw.map(([id, [[name]]]) => [id, name]), side === 'near' ? [['test.near', 'BOX_NEAR']] : [['test.near', 'BOX_NEAR'], ['test.far', 'BOX_FAR']]);
    // Those of the other side come without the wishes of the extension.
    assert.deepEqual(await heard(side === 'near' ? 1 : 2), side === 'near' ? ['["open","test.near","vscode-remote"]'] : ['["open","test.far","file"]', '["open","test.far",null]']);
    if (side === 'near') {
      h.send({ type: 'terminal', op: 'exit', id: open.id, code: 3 });
      assert.deepEqual(await heard(1), ['["close","test.near",3]']);
      assert.deepEqual(await terminal(), { id: open.id, op: 'close' });
      continue;
    }
    // The shell reports folders and commands of that computer.
    const report = text => h.send({ type: 'terminal', op: 'shellOutput', id: open.id, data: Buffer.from(text.split('|').map(part => '\x1b]633;' + part + ';' + open.secret + '\x07').join('')).toString('base64') });
    h.send({ type: 'terminal', op: 'pid', id: open.id, pid: 4, shell: 'bash', integrated: true });
    report('P;Cwd=/work');
    h.send({ type: 'terminal', op: 'shellOutput', id: open.id, data: Buffer.from('\x1b]633;E;ls;' + open.secret + '\x07\x1b]633;C\x07').toString('base64') });
    assert.deepEqual(await heard(2), ['["ls","/work"]', '["ls","/work"]']);
  }
  // A shell that someone opened. Extensions hear where it is.
  h.send({ type: 'terminal', op: 'shellOpened', own: true, id: 9, name: 'bash', path: '/bin/bash', args: [], cwd: root, shell: 'bash', pid: 5 });
  assert.deepEqual(await heard(2), ['["open","bash","file"]', '["open","bash","vscode-remote"]']);
  // One of this computer would look like one over there.
  for (const side of ['near', 'far']) {
    h.command(`test.${side}.wrong`);
    if (side === 'far') {
      let open;
      do open = await terminal(); while (open.op !== 'open');
      assert.equal(open.cwd, 'vscode-remote://test%2Bbox/tmp');
      await heard(2);
      continue;
    }
    const texts = [];
    while (texts.length < 5) texts.push((await h.told()).text);
    assert.equal(texts.filter(text => /^\["(open|close)","wrong"/.test(text)).length, 4, texts.join());
    assert.ok(texts.includes('A window with a folder of another computer can only open terminals there.'), texts.join());
  }

  for (const side of ['near', 'far']) assert.deepEqual(await ask(`test.${side}.kinds`), { 'pub.name': ['ui'] });

  // The folder comes before the computer, and that one before the user.
  for (const side of ['near', 'far']) assert.deepEqual(await ask(`test.${side}.settings`), ['folder', 'machine', 'machine']);
  // The other computer has said that it has its own way to the internet.
  assert.deepEqual(await ask('test.far.proxy'), ['http://there.test:1', ['here.test']]);
  assert.deepEqual(await ask('test.far.write'), ['written', 'machine', 'machine']);
  assert.equal(readFileSync(join(files, '.vscode/settings.json'), 'utf8'), '{\n  // Only here.\n  "box.one": "written", "box.machine": "folder"\n}\n');

  h.command('test.near.move');
  assert.deepEqual(await h.next('movedThere'), { type: 'movedThere', path, newPath: address(join(files, 'moved.txt')) });
  assert.equal(readFileSync(join(files, 'moved.txt'), 'utf8'), 'there\n');
  await h.stop();
});
