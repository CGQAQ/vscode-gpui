import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

function extension(p, activate, more) {
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'tools', displayName: 'Tools', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.90.0' },
    main: './index.cjs', activationEvents: ['*'], ...more,
  }));
  writeFileSync(join(p.dir, 'index.cjs'), 'exports.activate = ' + activate.toString());
}

test('the shells of the workbench learn what extensions add to each folder', async t => {
  const p = project(t);
  const second = join(p.dir, 'second');
  mkdirSync(second);
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify([{ name: 'App', path: p.root }, { name: 'Library', path: second }]) };
  extension(p, context => {
    const v = require('vscode');
    const all = context.environmentVariableCollection;
    all.description = 'Adds **tools**';
    all.append('PATH', ';tools');
    all.prepend('FIRST', 'a:', { applyAtShellIntegration: true });
    const library = v.workspace.workspaceFolders[1];
    all.getScoped({ workspaceFolder: library }).replace('ONLY', 'library');
    v.commands.registerCommand('test.clear', () => ['PATH', 'FIRST'].forEach(name => all.delete(name)));
    v.commands.registerCommand('test.same', () => all.append('PATH', ';tools'));
  });
  const h = await launch(t, p, p.dir);
  const { folders } = await h.next('terminalEnvironment');
  assert.equal(folders.length, 2);
  const change = (variable, value, kind, create = true, scripts = false) =>
    ({ extension: 'local.tools', variable, value, kind, create, scripts });
  const usual = [change('PATH', ';tools', 2), change('FIRST', 'a:', 3, false, true)];
  const [app, library] = folders.map(folder => folder.changes.sort((a, b) => a.kind - b.kind));
  assert.deepEqual(app, usual);
  assert.deepEqual(library, [change('ONLY', 'library', 1), ...usual]);
  assert.deepEqual(folders[0].about, { 'local.tools': 'Tools: Adds **tools**' });
  assert.equal(folders[0].report, `# Terminal Environment Changes

## Extension: local.tools

Adds **tools**

- \`PATH=\${env:PATH};tools\`
- \`FIRST=a:\${env:FIRST}\``);
  // Only a change is worth a word.
  h.command('test.same');
  h.command('test.clear');
  const none = (await h.next('terminalEnvironment')).folders;
  assert.deepEqual(none.map(folder => folder.changes), [[], [change('ONLY', 'library', 1)]]);
  assert.ok(!h.pendingTypes().includes('terminalEnvironment'));
  await h.stop();
});

test('without anything from extensions nothing is said', async t => {
  const p = project(t);
  extension(p, context => {
    context.environmentVariableCollection.replace('A', 'b');
    context.environmentVariableCollection.clear();
    setTimeout(() => require('vscode').window.showInformationMessage('"late"'), 400);
  });
  const h = await launch(t, p, p.dir);
  assert.equal(await h.message(), 'late');
  assert.ok(!h.pendingTypes().includes('terminalEnvironment'));
  await h.stop();
});
