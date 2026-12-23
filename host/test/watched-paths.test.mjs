import assert from 'node:assert/strict';
import { mkdirSync, symlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const manifest = { publisher: 'local', name: 'watched', version: '1.0.0', engines: { vscode: '^1.90.0' },
  main: 'test.cjs', contributes: { commands: [{ command: 'test.listen', title: 'Listen' }] } };
const source = `
  const { workspace, window, commands, RelativePattern, Uri } = require('vscode');
  const { basename } = require('node:path');
  exports.activate = context => commands.registerCommand('test.listen', () => {
    const report = value => window.showInformationMessage(JSON.stringify(value));
    const folder = workspace.workspaceFolders[0];
    const all = workspace.createFileSystemWatcher('**/*.txt');
    const near = workspace.createFileSystemWatcher(new RelativePattern(Uri.joinPath(folder.uri, 'out'), '*.txt'));
    for (const [name, watcher] of [['all', all], ['near', near]])
      watcher.onDidCreate(uri => report([name, basename(uri.fsPath)]));
    return report(workspace.getConfiguration('files', folder).get('watcherExclude')['.git/objects/**']);
  });
`;

test('files.watcherExclude and files.watcherInclude choose the folders that are watched', async t => {
  const p = project(t);
  const settings = join(p.root, '.vscode', 'settings.json');
  const linked = join(p.dir, 'linked');
  for (const folder of ['.vscode', 'src', 'out', 'build/deep', '.git/objects']) mkdirSync(join(p.root, folder), { recursive: true });
  mkdirSync(linked);
  // A junction needs no special rights.
  symlinkSync(linked, join(p.root, 'link'), 'junction');
  const rules = { 'files.watcherExclude': { out: true, '**/deep/**': true, 'src/**': false } };
  writeFileSync(settings, JSON.stringify(rules));
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify(manifest));
  writeFileSync(join(p.dir, 'test.cjs'), source);
  const h = await launch(t, p, p.dir);
  h.command('test.listen');
  assert.equal(await h.message(), true);

  // Whatever is left out would arrive before the file that ends each step.
  const create = path => writeFileSync(join(p.root, path), '');
  const pause = () => new Promise(done => setTimeout(done, 400));
  create('build/deep/hidden.txt');
  create('.git/objects/hidden.txt');
  create('link/hidden.txt');
  await pause();
  create('src/seen.txt');
  assert.deepEqual(await h.message(), ['all', 'seen.txt']);

  // An extension that asks for one folder hears about it anyway.
  create('out/asked.txt');
  assert.deepEqual(await h.message(), ['near', 'asked.txt']);

  writeFileSync(settings, JSON.stringify({ 'files.watcherExclude': { src: true }, 'files.watcherInclude': ['link'] }));
  await pause();
  create('src/hidden.txt');
  await pause();
  create('link/linked.txt');
  assert.deepEqual(await h.message(), ['all', 'linked.txt']);
  create('build/deep/seen.txt');
  assert.deepEqual(await h.message(), ['all', 'seen.txt']);
  await h.stop();
});
