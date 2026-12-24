import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

test('extensions read the settings of Workspace Trust, and reach the banner but not the decision', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'trust', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), "const v = require('vscode'); exports.activate = " + (async () => {
    const security = v.workspace.getConfiguration('security');
    const names = ['enabled', 'startupPrompt', 'banner', 'untrustedFiles', 'emptyWindow'];
    const defaults = names.map(name => security.inspect('workspace.trust.' + name).defaultValue);
    const hosts = ['restrictUNCAccess', 'allowedUNCHosts'].map(name => security.inspect(name)?.defaultValue ?? null);
    const commands = await v.commands.getCommands(true);
    const found = ['workbench.action.focusBanner', 'workbench.banner.focusBanner', 'workbench.banner.focusNextAction',
      'workbench.banner.focusPreviousAction', 'workbench.trust.manage'].map(id => commands.includes(id));
    await v.window.showInformationMessage(JSON.stringify({ defaults, hosts, found }));
  }).toString());
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), {
    defaults: [true, 'once', 'untilDismissed', 'prompt', true],
    hosts: process.platform === 'win32' ? [true, []] : [null, null],
    found: [true, true, true, true, false],
  });
  await h.stop();
});
