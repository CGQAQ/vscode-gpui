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
