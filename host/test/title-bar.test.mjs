import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

function run(t, activate) {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'title', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), "const v = require('vscode'); exports.activate = " + activate.toString());
  return launch(t, p, p.dir);
}

test('extensions read the settings of the title bar and find its commands', async t => {
  const h = await run(t, async () => {
    const window = v.workspace.getConfiguration('window');
    const names = ['titleBarStyle', 'customTitleBarVisibility', 'menuStyle', 'dialogStyle', 'controlsStyle'];
    const defaults = names.map(name => window.inspect(name)?.defaultValue ?? null);
    const commands = await v.commands.getCommands(true);
    const found = ['showCustomTitleBar', 'hideCustomTitleBar', 'hideCustomTitleBarInFullScreen',
      'toggle.toggleCustomTitleBar', 'registerWindowTitleVariable'].map(id => commands.includes(id));
    await v.window.showInformationMessage(JSON.stringify({ defaults, found }));
  });
  const mac = process.platform === 'darwin';
  assert.deepEqual(await h.message(), {
    defaults: ['custom', 'auto', mac ? 'native' : 'inherit', 'native', mac ? null : 'native'],
    found: [true, true, true, true, true],
  });
  await h.stop();
});

test('a registered variable follows the text of its context key', async t => {
  const h = await run(t, async () => {
    const run = v.commands.executeCommand;
    await run('setContext', 'demo.branch', 'main');
    await run('registerWindowTitleVariable', 'branch', 'demo.branch');
    // The first name of a key stays, and only text counts.
    await run('registerWindowTitleVariable', 'other', 'demo.branch');
    await run('registerWindowTitleVariable', 'count', 'demo.count');
    await run('setContext', 'demo.count', 3);
    await run('setContext', 'demo.branch', 'topic');
    await run('setContext', 'demo.branch', undefined);
  });
  for (const values of [{ branch: 'main' }, { branch: 'topic' }, {}]) {
    assert.deepEqual(await h.next('titleVariables'), { type: 'titleVariables', values });
  }
  await h.stop();
});
