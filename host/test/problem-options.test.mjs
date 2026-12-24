import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

test('extensions read the settings for problems and their defaults', async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({ 'problems.decorations.enabled': false }));
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'problems', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), "const v = require('vscode'); exports.activate = " + (async () => {
    const names = ['visibility', 'decorations.enabled', 'defaultViewMode', 'autoReveal', 'sortOrder', 'showCurrentInStatus'];
    const settings = v.workspace.getConfiguration('problems');
    await v.window.showInformationMessage(JSON.stringify({
      defaults: names.map(name => settings.inspect(name).defaultValue), enabled: settings.get('decorations.enabled'),
    }));
  }).toString());
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), { defaults: [true, true, 'tree', true, 'severity', false], enabled: false });
  await h.stop();
});
