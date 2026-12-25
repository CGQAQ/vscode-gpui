import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

function extension(t, contributes, activate, folders = '[]') {
  const p = project(t);
  const dir = join(p.dir, 'extension');
  mkdirSync(dir);
  writeFileSync(join(dir, 'package.json'), JSON.stringify({
    name: 'loose', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: './index.cjs',
    activationEvents: ['*'], contributes,
  }));
  writeFileSync(join(dir, 'index.cjs'), 'exports.activate = ' + activate.toString());
  if (folders) p.env = { CODE_GPUI_WORKSPACE_FOLDERS: folders };
  return { ...p, extension: dir };
}

test('a window without a folder has no workspace, but keeps settings, storage, terminals and tasks', async t => {
  const p = extension(t, {
    commands: [{ command: 'loose.inspect', title: 'Inspect' }],
    configuration: { properties: { 'loose.value': { type: 'number', default: 1 } } },
  }, context => {
    const v = require('vscode');
    const show = value => v.window.showInformationMessage(JSON.stringify(value ?? null));
    v.commands.registerCommand('loose.inspect', async () => {
      await context.workspaceState.update('seen', 7);
      const failed = await v.workspace.getConfiguration('loose').update('value', 3, v.ConfigurationTarget.Workspace)
        .then(() => false, () => true);
      show({
        folders: v.workspace.workspaceFolders === undefined, name: v.workspace.name === undefined,
        file: v.workspace.workspaceFile === undefined, root: v.workspace.rootPath === undefined,
        found: await v.workspace.findFiles('**/*'), relative: v.workspace.asRelativePath(__filename) === __filename,
        folder: v.workspace.getWorkspaceFolder(v.Uri.file(__filename)) === undefined,
        storage: context.storageUri === undefined, seen: context.workspaceState.get('seen'),
        failed, value: v.workspace.getConfiguration('loose').get('value'),
      });
    });
    v.commands.registerCommand('loose.set', async () => {
      await v.workspace.getConfiguration('loose').update('value', 9);
      show(v.workspace.getConfiguration('loose').inspect('value'));
    });
    v.commands.registerCommand('loose.terminal', () => v.window.createTerminal('Loose').show());
    v.commands.registerCommand('loose.add', () => show(
      v.workspace.updateWorkspaceFolders(0, 0, { uri: v.Uri.file(__dirname) })));
  });
  const h = await launch(t, p, p.extension);
  h.command('loose.inspect');
  assert.deepEqual(await h.message(), {
    folders: true, name: true, file: true, root: true, found: [], relative: true, folder: true, storage: true, seen: 7,
    failed: true, value: 1,
  });

  // The one place left for a setting is the user's own file.
  h.command('loose.set');
  const saved = await h.message();
  assert.equal(saved.globalValue, 9);
  assert.equal(saved.workspaceValue, undefined);
  assert.equal(JSON.parse(readFileSync(join(p.dir, 'state/settings.json'), 'utf8'))['loose.value'], 9);

  h.command('loose.terminal');
  const { event } = await h.next('terminal');
  assert.equal(event.cwd, p.root);

  // The first folder turns this window into one for that folder.
  h.command('loose.add');
  assert.equal(await h.message(), true);
  assert.deepEqual(await h.next('window'), { type: 'window', op: 'add', paths: [p.extension] });
  await h.stop();
});

test('extensions open folders and windows through the workbench', async t => {
  const p = extension(t, { commands: [{ command: 'loose.open', title: 'Open' }] }, () => {
    const v = require('vscode');
    v.commands.registerCommand('loose.open', async (id, uri, options) => {
      const target = uri && v.Uri.parse(uri);
      if (options?.filesToOpen) options.filesToOpen = options.filesToOpen.map(file => v.Uri.parse(file));
      await v.commands.executeCommand(id, ...(target || options === undefined ? [target, options] : [options]))
        .then(value => v.window.showInformationMessage(JSON.stringify(value ?? null)),
          error => v.window.showInformationMessage(JSON.stringify(error.message)));
    });
  });
  const h = await launch(t, p, p.extension);
  async function open(...args) {
    h.send({ type: 'command', id: 'loose.open', args });
    const { type: _, ...event } = await h.next('window');
    assert.equal(await h.message(), null);
    return event;
  }
  const folder = fileUri(p.dir);
  assert.deepEqual(await open('vscode.openFolder'), { op: 'pick' });
  assert.deepEqual(await open('vscode.openFolder', folder), { op: 'open', paths: [p.dir], files: [] });
  assert.deepEqual(await open('vscode.openFolder', folder, true), { op: 'open', paths: [p.dir], files: [], place: 'new' });
  assert.deepEqual(await open('vscode.openFolder', folder, { forceReuseWindow: true, filesToOpen: [fileUri(p.path)] }),
    { op: 'open', paths: [p.dir], files: [p.path], place: 'same' });
  assert.deepEqual(await open('vscode.newWindow'), { op: 'new', place: 'new' });
  assert.deepEqual(await open('removeRootFolder', folder), { op: 'remove', paths: [p.dir] });
  assert.deepEqual(await open('vscode.removeFromRecentlyOpened', folder), { op: 'forget', paths: [p.dir] });
  assert.deepEqual(await open('vscode.removeFromRecentlyOpened', 'vscode-remote://host/work'), { op: 'forget', paths: ['vscode-remote://host/work'] });
  assert.deepEqual(await open('vscode.openFolder', 'vscode-remote://host/work', true), { op: 'open', paths: ['vscode-remote://host/work'], files: [], place: 'new' });
  assert.deepEqual(await open('vscode.newWindow', null, { remoteAuthority: 'test+box' }), { op: 'new', place: 'new', authority: 'test+box' });
  assert.deepEqual(await open('vscode.newWindow', null, { reuseWindow: true }), { op: 'new', place: 'same' });
  assert.deepEqual(await open('vscode.openFolder', 'memfs:/wo%20rk', { filesToOpen: ['memfs:/wo%20rk/a.txt'] }),
    { op: 'open', paths: ['memfs:/wo%20rk'], files: ['memfs:/wo%20rk/a.txt'] });
  assert.deepEqual(await open('removeRootFolder', 'memfs:/work'), { op: 'remove', paths: ['memfs:/work'] });

  h.send({ type: 'command', id: 'loose.open', args: ['vscode.openFolder', 'untitled:work'] });
  assert.match(await h.message(), /Expected the address of a file or a folder/);
  assert.ok(!h.pendingTypes().includes('window'));
  await h.stop();
});
