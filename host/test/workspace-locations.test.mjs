import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

for (const multi of [false, true]) {
  test('lazy workspace folder locations retain folder identity in ' + (multi ? 'a named workspace' : 'a single folder'), async t => {
    const p = project(t);
    const roots = [{ path: p.root, name: basename(p.root) }];
    if (multi) {
      const file = join(p.dir, 'Team.code-workspace');
      const sibling = join(p.dir, 'Library #2');
      const nested = join(sibling, 'nested');
      mkdirSync(nested, { recursive: true });
      roots.push({ path: sibling, name: 'App' }, { path: nested, name: 'App' });
      writeFileSync(file, JSON.stringify({ folders: roots }));
      p.env = { CODE_GPUI_WORKSPACE_FILE: file, CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(roots) };
    }
    writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
      publisher: 'local', name: 'locations', version: '1.0.0', engines: { vscode: '^1.150.0' },
      enabledApiProposals: ['workspaceFolderLocations'], activationEvents: ['*'], main: 'test.cjs',
    }));
    writeFileSync(join(p.dir, 'test.cjs'), `
      const { workspace, window, commands, Uri } = require('vscode');
      exports.activate = async () => {
        const folders = workspace.workspaceFolders;
        const lazy = folders.every(f => f.locations === undefined);
        const changes = [];
        const ready = Promise.withResolvers();
        const observe = () => workspace.onDidChangeWorkspaceFolderLocations(event => {
          changes.push(event.workspaceFolders.map(folder => folders.indexOf(folder)));
          if (folders.every(f => f.locations)) ready.resolve();
        });
        const removed = observe();
        const subscription = observe();
        removed.dispose();
        await ready.promise;
        subscription.dispose();
        const cached = folders.map(f => f.locations);
        const again = observe();
        // Wait for preceding RPCs without relying on a timer.
        await commands.getCommands();
        again.dispose();
        window.showInformationMessage(JSON.stringify({
          lazy, changes,
          folders: folders.map((f, i) => ({
            name: f.name,
            stable: f.locations === cached[i] && Object.isFrozen(f.locations),
            locations: f.locations?.map(l => [l.name, Uri.isUri(l.uri) && l.uri.fsPath]),
          })),
        }));
      };
    `);
    const h = await launch(t, p, p.dir);
    assert.deepEqual(await h.message(), {
      lazy: true, changes: roots.map((_, i) => [i]),
      folders: roots.map(({ name, path }) => ({ name, stable: true, locations: [[basename(path), path]] })),
    });
    await h.stop();
  });
}
