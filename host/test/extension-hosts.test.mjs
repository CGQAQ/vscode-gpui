import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import { launch, project } from './helpers.mjs';

// The same extension three times: in the usual host, in one for the web, and in one of its own.
const source = name => `
  const v = require('vscode');
  exports.activate = async context => {
    const on = (id, run) => context.subscriptions.push(v.commands.registerCommand('${name}.' + id, run));
    const say = value => v.window.showInformationMessage(JSON.stringify(value));
    on('where', () => typeof process === 'undefined' ? 'web' : process.pid);
    on('add', (a, b) => a + b);
    on('identity', () => [v.env.machineId, v.env.sessionId, v.env.isNewAppInstall, v.env.isTelemetryEnabled]);
    on('call', async (id, ...args) => say(await v.commands.executeCommand(id, ...args)));
    on('fail', async (id, ...args) => { try { await v.commands.executeCommand(id, ...args); } catch (error) { say(error.message); } });
    on('read', async uri => say(new TextDecoder().decode(await v.workspace.fs.readFile(v.Uri.parse(uri)))));
    on('count', async () => {
      const count = context.globalState.get('count', 0) + 1;
      await context.globalState.update('count', count);
      return count;
    });
    on('pick', async () => say(await v.window.showQuickPick(['${name} 1', '${name} 2'])));
    on('panel', () => {
      const panel = v.window.createWebviewPanel('${name}.page', '${name}', 1, { enableScripts: true });
      panel.webview.html = '<p>${name}';
      panel.webview.onDidReceiveMessage(text => panel.webview.postMessage('${name} has ' + text));
    });
    on('stand', () => { for (;;); });
    v.languages.registerHoverProvider('plaintext', { provideHover: () => new v.Hover('${name}') });
    v.workspace.registerFileSystemProvider('${name}', {
      onDidChangeFile: new v.EventEmitter().event, watch: () => new v.Disposable(() => {}),
      stat: () => ({ type: 1, ctime: 0, mtime: 0, size: 1 }), readFile: uri => new TextEncoder().encode('${name}' + uri.path),
      readDirectory: () => [], createDirectory() {}, writeFile() {}, delete() {}, rename() {},
    });
    v.workspace.onWillSaveTextDocument(event => event.waitUntil(Promise.resolve([
      v.TextEdit.insert(event.document.positionAt(event.document.getText().length), ' ${name}')])));
    v.workspace.onDidChangeTextDocument(({ document }) => on.text = document.getText());
    on('text', () => on.text);
    const item = v.window.createStatusBarItem('${name}.item');
    item.text = '${name}';
    item.command = '${name}.status';
    item.show();
    on('status', () => say('${name} status'));
    v.window.createTreeView('${name}.tree', { treeDataProvider: {
      getChildren: node => node ? [] : ['${name} row'], getTreeItem: label => new v.TreeItem(label),
    }});
  };
`;

function extension(p, name, manifest) {
  const root = join(p.dir, name);
  mkdirSync(root);
  writeFileSync(join(root, 'package.json'), JSON.stringify({
    name, publisher: 'sample', version: '1.0.0', engines: { vscode: '^1.95.0' }, activationEvents: ['*'],
    contributes: { views: { explorer: [{ id: name + '.tree', name }] }, 
      commands: ['where', 'add', 'call', 'fail', 'read', 'count', 'pick', 'panel', 'stand', 'text', 'status', 'identity']
        .map(command => ({ command: name + '.' + command, title: command })) },
    ...manifest,
  }));
  writeFileSync(join(root, 'index.js'), source(name));
  return root;
}

async function start(t, settings, p = project(t)) {
  if (!p.extensions) {
    mkdirSync(join(p.root, '.vscode'));
    p.extensions = [
      extension(p, 'node', { main: './index.js' }), extension(p, 'web', { browser: './index.js' }),
      extension(p, 'apart', { main: './index.js' }),
    ];
  }
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify({ 'extensions.experimental.affinity': { 'sample.apart': 4 }, ...settings }));
  const h = await launch(t, p, ...p.extensions);
  const run = (id, ...args) => { h.send({ type: 'command', id, args }); };
  const ask = async (id, ...args) => { run(id, ...args); return h.message(); };
  return { h, p, run, ask };
}

const names = ['node', 'web', 'apart'];
const alive = pid => { try { return process.kill(pid, 0); } catch { return false; } };
async function gone(pid) {
  for (let i = 0; i < 150 && alive(pid); i++) await sleep(100);
  return !alive(pid);
}

test('extensions of three hosts work together', async t => {
  const { h, p, run, ask } = await start(t);
  const [node, web, apart] = [await ask('node.call', 'node.where'), await ask('node.call', 'web.where'), await ask('web.call', 'apart.where')];
  assert.equal(web, 'web');
  assert.ok(node && apart && node !== apart);
  // Each one calls all others.
  for (const from of names) for (const to of names) assert.equal(await ask(from + '.call', to + '.add', 1, 2), 3);

  // They have the same numbers for the computer and for this window.
  const known = await ask('node.call', 'node.identity');
  assert.match(known[0], /^[\da-f]{64}$/);
  assert.deepEqual(known.slice(2), [true, false]);
  for (const name of names) assert.deepEqual(await ask('node.call', name + '.identity'), known);

  h.send({ type: 'runtimeInfo' });
  const { extensions } = await h.next('runtimeInfo');
  assert.deepEqual(extensions.map(e => [e.id, e.host, e.status]).sort(), [
    ['sample.apart', 'Extension Host 2', 'Active'], ['sample.node', undefined, 'Active'], ['sample.web', 'Extension Host (Worker)', 'Active']]);

  // They all know the document, tell something about it and may change it before it is saved.
  const doc = { type: 'document', languageId: 'plaintext', path: p.path, version: 1, text: 'one', active: true, dirty: true };
  h.send(doc);
  h.send({ ...doc, version: 2, text: 'two' });
  for (const name of names) assert.equal(await ask('node.call', name + '.text'), 'two');
  h.send({ type: 'language', feature: 'hover', path: p.path, version: 2, position: { line: 0, character: 0 }, id: 1 });
  assert.deepEqual((await h.next('lookup')).hovers.map(hover => hover.contents[0].value).sort(), [...names].sort());
  h.send({ type: 'prepareSave', reason: 'manual', session: 5, path: p.path, version: 2 });
  let text = 'two';
  for (let version = 3; version < 6; version++) {
    const edit = await h.next('edit');
    text = edit.text;
    h.send({ ...doc, version, text });
    h.result(edit);
  }
  await h.next('preparedSave');
  assert.deepEqual(text.split(' ').sort(), ['two', ...names].sort());

  // What one of them shows, only that one hears of.
  for (const name of names) {
    run(name + '.panel');
    const panel = await h.next('panel');
    assert.equal(panel.html, '<p>' + name);
    h.send({ type: 'webviewMessage', id: panel.id, message: 'mail' });
    assert.equal((await h.next('postMessage')).message, name + ' has mail');
    run(name + '.pick');
    h.result(await h.next('pick'), 1);
    assert.equal(await h.message(), name + ' 2');
    for (const from of names) assert.equal(await ask(from + '.read', name + ':/file'), name + '/file');
    assert.equal(await ask(name + '.status'), name + ' status');
    h.command(name + '.tree.focus');
    for (;;) {
      const { tree } = await h.next('tree');
      if (tree.rows[0]?.label === name + ' row') break;
    }
  }
  await h.stop();
  assert.ok(await gone(apart));
});

test('stored data stays, and no process does', async t => {
  let { h, p, ask } = await start(t);
  const count = async () => { const found = []; for (const name of names) found.push(await ask('node.call', name + '.count')); return found; };
  assert.deepEqual(await count(), [1, 1, 1]);
  const first = await ask('node.call', 'apart.where');
  await h.stop();
  assert.ok(await gone(first));
  ({ h, ask } = await start(t, {}, p));
  assert.deepEqual(await count(), [2, 2, 2]);
  const second = await ask('node.call', 'apart.where');
  await h.crash();
  assert.ok(await gone(second), 'ends with the first host');
  // One that stands still can't notice that.
  let run;
  ({ h, ask, run } = await start(t, {}, p));
  const third = await ask('node.call', 'apart.where');
  run('apart.stand');
  await sleep(500);
  assert.ok(alive(third));
  await h.crash();
  assert.ok(await gone(third), 'ends although it stands still');
});

test('the others go on if a host ends', async t => {
  const { h, p, ask } = await start(t);
  // The one for the web can start later than the others.
  assert.equal(await ask('node.call', 'web.where'), 'web');
  process.kill(await ask('node.call', 'apart.where'), 'SIGKILL');
  const lost = await h.next('pick');
  assert.match(lost.title, /^Extension Host 2 terminated unexpectedly.*running: sample\.apart\.$/);
  assert.deepEqual([lost.notice.level, lost.items[0].label], ['error', 'Restart Extension Host']);
  h.send({ type: 'document', languageId: 'plaintext', path: p.path, version: 1, text: 'one', active: true });
  h.send({ type: 'language', feature: 'hover', path: p.path, version: 1, position: { line: 0, character: 0 }, id: 1 });
  assert.deepEqual((await h.next('lookup')).hovers.map(hover => hover.contents[0].value).sort(), ['node', 'web']);
  assert.equal(await ask('web.call', 'node.add', 1, 1), 2);
  assert.equal(typeof await ask('node.fail', 'apart.add', 1, 1), 'string');
  h.result(lost, 0);
  assert.equal((await h.next('nativeCommand')).id, 'workbench.action.restartExtensionHost');
  await h.stop(/.*terminated unexpectedly.*/);
});

test('settings decide which hosts there are', async t => {
  let { h, p, ask } = await start(t, { 'extensions.webWorker': false, 'extensions.experimental.affinity': {} });
  assert.equal(await ask('node.call', 'apart.where'), await ask('node.call', 'node.where'));
  assert.equal(typeof await ask('node.fail', 'web.add', 1, 2), 'string');
  const idle = await h.next('extensionRuntime');
  assert.deepEqual([idle.id, idle.status], ['sample.web', 'Does not run, because extensions.webWorker is off']);
  await h.stop();
  p.extensions.pop();
  ({ h, ask } = await start(t, { 'extensions.webWorker': true }, p));
  assert.equal(await ask('node.call', 'web.where'), 'web');
  await h.stop();
});
