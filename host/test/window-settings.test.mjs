import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

test('extensions read the settings for windows and run their commands', async t => {
  const p = project(t);
  const mac = process.platform === 'darwin';
  const defaults = {
    'security.promptForLocalFileProtocolHandling': true,
    'window.border': 'default',
    'window.confirmSaveUntitledWorkspace': true,
    'window.doubleClickIconToClose': false,
    'window.openWithoutArgumentsInNewWindow': mac ? 'off' : 'on',
  };
  const commands = ['installCommandLine', 'toggleWindowAlwaysOnTop', 'revealUserDataFolder']
    .map(name => 'workbench.action.' + name);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'windows', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { commands, window, workspace } = require('vscode');
    exports.activate = async () => {
      const settings = workspace.getConfiguration();
      const read = ${JSON.stringify(Object.keys(defaults))}.map(key => [key, settings.inspect(key)?.defaultValue]);
      window.showInformationMessage(JSON.stringify(Object.fromEntries(read)));
      for (const id of ${JSON.stringify(commands)}) await commands.executeCommand(id);
    };
  `);
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), defaults);
  for (const id of commands) {
    const request = await h.next('nativeCommand');
    assert.equal(request.id, id);
    h.result(request, { ok: true });
  }
  await h.stop();
});
