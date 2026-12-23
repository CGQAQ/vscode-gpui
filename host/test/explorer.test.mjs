import assert from 'node:assert/strict';
import { mkdirSync, renameSync, rmdirSync, unlinkSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

test('Explorer smoke fixture observes each file and folder operation once', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test/fixture'));
  const message = async () => (await h.next('message')).text;
  for (let i = 0; i < 2; i++) {
    h.command('test.watchExplorer');
    assert.equal(await message(), 'Explorer ready');
  }
  for (const folder of [false, true]) {
    const path = join(p.root, 'a #1');
    const newPath = join(p.root, 'b %2');
    if (folder) mkdirSync(path);
    else writeFileSync(path, 'test');
    h.send({ type: 'fileOperation', operation: 'create', folder, path });
    assert.equal(await message(), 'Explorer create a #1');
    renameSync(path, newPath);
    h.send({ type: 'fileOperation', operation: 'rename', folder, path, newPath });
    assert.equal(await message(), 'Explorer rename a #1 -> b %2');
    if (folder) rmdirSync(newPath);
    else unlinkSync(newPath);
    h.send({ type: 'fileOperation', operation: 'delete', folder, path: newPath });
    assert.equal(await message(), 'Explorer delete b %2');
  }
  await h.stop();
});

test('Raw watchers stay independent and folder rename listeners see the retargeted editor and tab', async t => {
  const p = project(t);
  const path = join(p.root, 'app');
  const newPath = join(p.root, 'app #2');
  mkdirSync(path);
  writeFileSync(join(path, 'item.txt'), 'saved');
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'local', name: 'explorer', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: 'test.cjs',
    contributes: { commands: [{ command: 'test.listen', title: 'Listen' }] },
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { workspace, window, commands, Uri } = require('vscode');
    exports.activate = context => commands.registerCommand('test.listen', () => {
      const report = value => window.showInformationMessage(JSON.stringify(value));
      const uri = u => [u instanceof Uri, u.scheme, u.fsPath];
      const watcher = workspace.createFileSystemWatcher('**/*.watch');
      context.subscriptions.push(
        watcher,
        watcher.onDidCreate(u => report(['watch create', uri(u)])),
        watcher.onDidDelete(u => report(['watch delete', uri(u)])),
        workspace.onDidCreateFiles(e => report(['create', e.files.map(uri)])),
        workspace.onDidDeleteFiles(e => report(['delete', e.files.map(uri)])),
        workspace.onDidRenameFiles(e => report({
          files: e.files.map(({oldUri, newUri}) => [uri(oldUri), uri(newUri)]),
          documents: workspace.textDocuments.map(d => d.fileName),
          text: window.activeTextEditor.document.getText(),
          tab: window.tabGroups.activeTabGroup.activeTab.input.uri.fsPath,
        })),
      );
      return report('listening');
    });
  `);
  const h = await launch(t, p, p.dir);
  h.command('test.listen');
  assert.equal(await h.message(), 'listening');
  const raw = join(p.root, 'example.watch');
  const uri = path => [true, 'file', path];
  writeFileSync(raw, '');
  assert.deepEqual(await h.message(), ['watch create', uri(raw)]);
  h.send({ type: 'fileOperation', operation: 'create', path: raw, folder: false });
  assert.deepEqual(await h.message(), ['create', [uri(raw)]]);
  unlinkSync(raw);
  h.send({ type: 'fileOperation', operation: 'delete', path: raw, folder: false });
  const messages = [await h.message(), await h.message()];
  assert.deepEqual(messages.sort(), [['delete', [uri(raw)]], ['watch delete', uri(raw)]]);

  const open = path => {
    h.send({ type: 'document', path, languageId: 'plaintext', text: 'unsaved', version: 2, dirty: true, active: true });
    h.send({ type: 'tabs', tabs: [{ id: 'item', title: 'item.txt', path, kind: 'text', dirty: true }],
      active: 0, groups: [{ id: 1, active: 0, indices: [0] }] });
  };
  open(join(path, 'item.txt'));
  renameSync(path, newPath);
  h.send({ type: 'close', path: join(path, 'item.txt') });
  const child = join(newPath, 'item.txt');
  open(child);
  h.send({ type: 'fileOperation', operation: 'rename', folder: true, path, newPath });
  assert.deepEqual(await h.message(), {
    files: [[uri(path), uri(newPath)]], documents: [child], text: 'unsaved', tab: child,
  });
  await h.stop();
});

test('Explorer dispatches one will/did pair for each selected batch and supports canceling edits', async t => {
  const p = project(t);
  const files = [p.path, join(p.root, 'two.js')];
  const target = join(p.root, 'target folder');
  writeFileSync(files[1], 'second');
  mkdirSync(target);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'local', name: 'explorer-batch', version: '1.0.0', engines: { vscode: '^1.90.0' },
    main: 'test.cjs', contributes: { commands: [{ command: 'test.listen', title: 'Listen' }] },
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { workspace, window, commands, WorkspaceEdit, Position } = require('vscode');
    exports.activate = context => commands.registerCommand('test.listen', () => {
      const report = value => window.showInformationMessage(JSON.stringify(value));
      const moved = e => e.files.map(f => [f.oldUri.fsPath, f.newUri.fsPath]);
      const created = e => e.files.map(uri => uri.fsPath);
      context.subscriptions.push(
        workspace.onWillCreateFiles(e => report(['will copy', created(e)])),
        workspace.onDidCreateFiles(e => report(['did copy', created(e)])),
        workspace.onWillRenameFiles(e => {
          report(['will move', moved(e)]);
          const edit = new WorkspaceEdit();
          edit.insert(e.files[1].oldUri, new Position(0, 0), 'hello ');
          e.waitUntil(Promise.resolve(edit));
        }),
        workspace.onDidRenameFiles(e => report(['did move', moved(e)])),
      );
      return report('listening');
    });
  `);
  const h = await launch(t, p, p.dir);
  h.command('test.listen');
  assert.equal(await h.message(), 'listening');
  const copies = files.map((_, i) => join(target, 'copy ' + i + '.js'));
  const operations = copies.map(path => ({ operation: 'create', path }));
  h.send({ type: 'prepareFileOperation', operations, session: 1 });
  assert.deepEqual(await h.message(), ['will copy', copies]);
  assert.deepEqual((await h.next('fileOperationReady')).changes, []);
  for (const path of copies) writeFileSync(path, 'copy');
  h.send({ type: 'fileOperation', operations });
  assert.deepEqual(await h.message(), ['did copy', copies]);
  const moves = files.map((path, i) => ({ operation: 'rename', path, newPath: join(target, i + '.js') }));
  const pairs = moves.map(x => [x.path, x.newPath]);
  for (const session of [2, 3]) {
    h.send({ type: 'prepareFileOperation', operations: moves, session });
    assert.deepEqual(await h.message(), ['will move', pairs]);
    assert.equal((await h.next('fileOperationReview')).session, session);
    h.result(await h.next('pick'), session === 2 ? 2 : 1);
    assert.deepEqual((await h.next('fileOperationReady')).changes,
      session === 2 ? undefined : [{ path: files[1], original: 'second', text: 'hello second' }]);
  }
  for (const pair of pairs) renameSync(...pair);
  h.send({ type: 'fileOperation', operations: moves });
  assert.deepEqual(await h.message(), ['did move', pairs]);
  await h.stop();
});

test('a folder or file outside the workspace is seen when it appears', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'local', name: 'late', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { workspace, window, RelativePattern, Uri } = require('vscode');
    exports.activate = context => {
      const report = kind => uri => window.showInformationMessage(JSON.stringify([kind, uri.fsPath]));
      for (const [folder, pattern] of [['late', '**'], ['config.json', '*']]) {
        const base = Uri.file(require('node:path').join(__dirname, folder));
        const watcher = workspace.createFileSystemWatcher(new RelativePattern(base, pattern));
        context.subscriptions.push(watcher, watcher.onDidCreate(report('create')), watcher.onDidDelete(report('delete')));
      }
      report('ready')(Uri.file(__dirname));
    };
  `);
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), ['ready', p.dir]);
  const late = join(p.dir, 'late'), config = join(p.dir, 'config.json');
  mkdirSync(late);
  writeFileSync(config, '{}');
  assert.deepEqual([await h.message(), await h.message()].sort(), [['create', config], ['create', late]]);
  writeFileSync(join(late, 'one.txt'), '');
  assert.deepEqual(await h.message(), ['create', join(late, 'one.txt')]);
  unlinkSync(config);
  assert.deepEqual(await h.message(), ['delete', config]);
  // Nothing is reported as an error meanwhile.
  await h.stop();
});
