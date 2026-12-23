import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { collectSettings } from '../src/setting-contributions.mjs';
import { launch, project } from './helpers.mjs';

test('extensions read the settings of the settings editor and run its commands', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'settings', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  const activate = async () => {
    const ids = ['workbench.action.openGlobalSettings', 'workbench.action.openRawDefaultSettings',
      'workbench.action.configureLanguageBasedSettings', 'editor.action.defineKeybinding'];
    const known = await v.commands.getCommands(true);
    const behavior = v.workspace.getConfiguration('workbench.settings').inspect('settingsSearchTocBehavior').defaultValue;
    await v.window.showInformationMessage(JSON.stringify({ behavior, known: ids.every(id => known.includes(id)) }));
    await v.commands.executeCommand('workbench.action.openWorkspaceSettings', { query: 'tab size' });
  };
  writeFileSync(join(p.dir, 'test.cjs'), "const v = require('vscode'); exports.activate = " + activate.toString());
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), { behavior: 'filter', known: true });
  const request = await h.next('nativeCommand');
  assert.equal(request.id, 'workbench.action.openWorkspaceSettings');
  assert.deepEqual(request.arg, { query: 'tab size' });
  h.result(request, null, true);
  await h.stop();
});

test('settings name their extension, the order of their categories and their tags', () => {
  const group = (title, order) => ({ title, order, properties: {
    ['demo.' + title.toLowerCase()]: { type: 'boolean', default: true, tags: ['accessibility', 4, 'x'.repeat(65)] },
  } });
  const extension = configuration => ({
    description: { contributes: { configuration } }, info: { id: 'local.demo', name: 'Demo' }, label: text => text,
  });
  const found = collectSettings([extension([group('Later'), group('Demo'), group('Second', 2), group('First', 1)])], {});
  assert.deepEqual(found.map(item => [item.extension, item.title, item.rank]),
    [['Demo', 'Later', 2], ['Demo', 'Demo', 3], ['Demo', 'Second', 1], ['Demo', 'First', 0]]);
  assert.deepEqual(found[0].tags, ['accessibility']);
  const [single] = collectSettings([extension(group('Only'))], {});
  assert.deepEqual([single.extension, single.title], ['Only', 'Only']);
});
