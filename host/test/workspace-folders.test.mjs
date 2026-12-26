import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

test('workspace file, activation, search, watchers and configuration span named roots', async t => {
  const p = project(t);
  const second = join(p.dir, 'second');
  const nested = join(second, 'child');
  const file = join(p.dir, 'Team.code-workspace');
  const roots = [
    { path: p.root, name: 'App' }, { path: second, name: 'Library' }, { path: nested, name: 'Nested' },
  ];
  for (const { path } of roots) mkdirSync(join(path, '.vscode'), { recursive: true });
  const settings = join(second, '.vscode', 'settings.json');
  writeFileSync(settings, '{"demo.value":"local"}');
  writeFileSync(file, '{\n // retain the folders\n "folders":' + JSON.stringify(roots) + ',\n "settings":{"demo.value":"shared"},\n}\n');
  writeFileSync(join(second, 'activate.marker'), '');
  writeFileSync(join(second, 'other.js'), '');
  writeFileSync(join(nested, 'child.js'), '');
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'local', name: 'roots', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: 'test.cjs',
    activationEvents: ['workspaceContains:**/*.marker'],
    contributes: { configuration: { properties: { 'demo.value': { type: 'string', scope: 'resource' } } } },
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { workspace: w, window, RelativePattern, ConfigurationTarget, Uri } = require('vscode');
    exports.activate = async context => {
      const message = value => window.showInformationMessage(JSON.stringify(value));
      const roots = w.workspaceFolders;
      const other = Uri.joinPath(roots[1].uri, 'other.js');
      const child = Uri.joinPath(roots[2].uri, 'child.js');
      const search = async (pattern, max) => (await w.findFiles(pattern, undefined, max)).map(u => w.asRelativePath(u)).sort();
      const setting = uri => w.getConfiguration('demo', uri);
      const values = () => [undefined, roots[0].uri, other, child].map(u => setting(u).get('value'));
      const initial = values();
      await setting(other).update('value', 'edited', ConfigurationTarget.WorkspaceFolder);
      await setting().update('value', 'updated', ConfigurationTarget.Workspace);
      const edited = values();
      await setting(other).update('value', undefined, ConfigurationTarget.WorkspaceFolder);
      const watcher = w.createFileSystemWatcher('**/*.watch');
      context.subscriptions.push(watcher);
      watcher.onDidCreate(uri => message(w.asRelativePath(uri)));
      message({
        name: w.name, file: w.workspaceFile.fsPath,
        roots: roots.map(f => [f.index, f.name, f.uri.fsPath]),
        owner: w.getWorkspaceFolder(child).name, relative: w.asRelativePath(child, false),
        all: await search('**/*.js'), limited: await search('**/*.js', 1),
        scoped: await search(new RelativePattern(roots[1], '*.js')),
        initial, edited, removed: values(),
      });
    };
  `);
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(roots), CODE_GPUI_WORKSPACE_FILE: file };
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), {
    name: 'Team (Workspace)', file, roots: roots.map(({ name, path }, i) => [i, name, path]),
    owner: 'Nested', relative: 'child.js',
    all: ['App/test.js', 'Library/other.js', 'Nested/child.js'], limited: ['App/test.js'],
    scoped: ['Library/other.js'],
    initial: ['shared', 'shared', 'local', 'shared'],
    edited: ['updated', 'updated', 'edited', 'updated'],
    removed: ['updated', 'updated', 'updated', 'updated'],
  });
  assert.match(readFileSync(file, 'utf8'), /retain the folders/);
  assert.ok(readFileSync(file, 'utf8').includes(JSON.stringify(roots)));
  assert.deepEqual(JSON.parse(readFileSync(settings, 'utf8')), {});
  writeFileSync(join(second, 'secondary.watch'), '');
  assert.equal(await h.message(), 'Library/secondary.watch');
  await h.stop();
});

test('implicit configuration updates stay in the workspace and preserve a scoped language override', async t => {
  const p = project(t);
  const child = join(p.root, 'nested');
  const file = join(p.dir, 'Team.code-workspace');
  const roots = [{ path: p.root, name: 'Root' }, { path: child, name: 'Nested' }];
  mkdirSync(join(child, '.vscode'), { recursive: true });
  const settings = join(child, '.vscode', 'settings.json');
  writeFileSync(settings, '{"[javascript]":{"demo.language":1}}');
  writeFileSync(file, JSON.stringify({ folders: roots }));
  mkdirSync(join(p.dir, 'state'));
  const global = join(p.dir, 'state', 'settings.json');
  writeFileSync(global, '{"demo.value":"global"}');
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'local', name: 'implicit-settings', version: '1.0.0', engines: { vscode: '^1.90.0' },
    main: 'test.cjs', activationEvents: ['*'],
    contributes: { configuration: { properties: {
      'demo.resource': { type: 'string', scope: 'resource' },
      'demo.language': { type: 'number', scope: 'language-overridable' },
      'demo.value': { type: 'string', scope: 'window' },
    } } },
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { workspace: w, window, Uri } = require('vscode');
    exports.activate = async () => {
      const [root, nested] = w.workspaceFolders;
      const uri = Uri.joinPath(nested.uri, 'child.js');
      const lang = { uri, languageId: 'javascript' };
      await w.getConfiguration('demo').update('value', 'shared');
      await w.getConfiguration('demo', uri).update('resource', 'scoped');
      await w.getConfiguration('demo', lang).update('language', 2);
      const read = scope => w.getConfiguration('demo', scope).get('resource');
      window.showInformationMessage(JSON.stringify([read(root.uri), read(uri),
        w.getConfiguration('demo', lang).get('language')]));
    };
  `);
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(roots), CODE_GPUI_WORKSPACE_FILE: file };
  const h = await launch(t, p, p.dir);
  const values = await h.message();
  assert.deepEqual(JSON.parse(readFileSync(global, 'utf8')), { 'demo.value': 'global' });
  assert.deepEqual(values, ['', 'scoped', 2]);
  assert.deepEqual(JSON.parse(readFileSync(file, 'utf8')), { folders: roots, settings: { 'demo.value': 'shared' } });
  assert.deepEqual(JSON.parse(readFileSync(settings, 'utf8')), {
    '[javascript]': { 'demo.language': 2 }, 'demo.resource': 'scoped',
  });
  await h.stop();
});

test('file search stays within the requested root even when a glob contains a parent segment', async t => {
  const p = project(t);
  const other = join(p.dir, 'second');
  mkdirSync(other);
  writeFileSync(join(other, 'other.js'), '');
  writeFileSync(join(p.dir, 'outside.js'), '');
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'local', name: 'scoped-search', version: '1.0.0', engines: { vscode: '^1.90.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { workspace: w, window, RelativePattern } = require('vscode');
    exports.activate = async () => {
      const scoped = pattern => w.findFiles(new RelativePattern(w.workspaceFolders[0], pattern));
      window.showInformationMessage(JSON.stringify([
        (await w.findFiles('../outside.js')).length, (await scoped('../second/*.js')).length,
        (await scoped('*.js')).length,
      ]));
    };
  `);
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify([
    { path: p.root, name: 'App' }, { path: other, name: 'Other' },
  ]) };
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), [0, 0, 1]);
  await h.stop();
});
