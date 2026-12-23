import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

test('extensions read the layout settings and move the parts of the window', async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({
    'workbench.sideBar.location': 'right', 'workbench.activityBar.compact': true,
  }));
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'layout', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), "const v = require('vscode'); exports.activate = " + (async () => {
    const names = ['sideBar.location', 'statusBar.visible', 'activityBar.location', 'activityBar.compact',
      'activityBar.autoHide', 'activityBar.iconClickBehavior', 'layoutControl.type', 'view.showQuietly'];
    const settings = v.workspace.getConfiguration('workbench');
    const all = await v.commands.getCommands(true);
    const commands = ['alignPanelJustify', 'activityBarLocation.top', 'toggleMaximizedPanel', 'customizeLayout']
      .map(name => 'workbench.action.' + name);
    await v.window.showInformationMessage(JSON.stringify({
      defaults: names.map(name => settings.inspect(name).defaultValue),
      set: [settings.get('sideBar.location'), settings.get('activityBar.compact')],
      missing: commands.filter(id => !all.includes(id)),
    }));
    for (const id of commands) await v.commands.executeCommand(id);
    await v.window.showInformationMessage('"done"');
  }).toString());
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), {
    defaults: ['left', true, 'default', false, false, 'toggle', 'both', {}],
    set: ['right', true],
    missing: [],
  });
  for (const name of ['alignPanelJustify', 'activityBarLocation.top', 'toggleMaximizedPanel', 'customizeLayout']) {
    const request = await h.next('nativeCommand');
    assert.equal(request.id, 'workbench.action.' + name);
    h.result(request);
  }
  assert.equal(await h.message(), 'done');
  await h.stop();
});
