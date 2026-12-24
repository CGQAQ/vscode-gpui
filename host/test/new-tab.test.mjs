import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

test('extensions read where new tabs and files open, and find the small commands for them', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'tabs', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), "const v = require('vscode'); exports.activate = " + (async () => {
    const names = ['workbench.editor.newTabButton', 'window.openFilesInNewWindow'];
    const defaults = names.map(name => v.workspace.getConfiguration().inspect(name).defaultValue);
    const ids = ['workbench.action.files.newUntitledFileFromNewTabButton',
      'workbench.action.files.newMarkdownDocumentFromNewTabButton', 'workbench.action.browser.open.fromNewTabButton',
      'workbench.action.showEditorsInGroup', 'openEditors.closeAll', 'openEditors.newUntitledFile', 'addRootFolder',
      'setRootFolder', 'removeRootFolder', 'vscode.removeFromRecentlyOpened', 'menu.resetHiddenStates'];
    const known = new Set(await v.commands.getCommands(true));
    await v.window.showInformationMessage(JSON.stringify([defaults, ids.filter(id => !known.has(id))]));
    await v.commands.executeCommand('openEditors.newUntitledFile');
  }).toString());
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), [[false, 'off'], []]);
  assert.equal((await h.next('nativeCommand')).id, 'openEditors.newUntitledFile');
  await h.stop();
});
