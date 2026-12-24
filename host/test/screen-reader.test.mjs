import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const expected = {
  'accessibility.dimUnfocused.enabled': false,
  'accessibility.dimUnfocused.opacity': 0.75,
  'accessibility.underlineLinks': false,
  'accessibility.windowTitleOptimized': true,
  'accessibility.debugWatchVariableAnnouncements': true,
};

test('the window has the defaults of VS Code for a screen reader, and its command', async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify({ 'accessibility.dimUnfocused.opacity': 0.5 }));
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'spoken', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
    contributes: { views: { explorer: [{ id: 'spoken.birds', name: 'Birds' }] } },
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { commands, window, workspace, StatusBarAlignment } = require('vscode');
    exports.activate = async () => {
      const config = workspace.getConfiguration();
      const defaults = Object.fromEntries(${JSON.stringify(Object.keys(expected))}
        .map(name => [name, config.inspect(name).defaultValue]));
      const id = 'editor.action.announceCursorPosition';
      const known = (await commands.getCommands(true)).includes(id);
      const count = window.createStatusBarItem('count', StatusBarAlignment.Left);
      count.text = '$(eye) 3';
      count.accessibilityInformation = { label: '3 birds' };
      count.show();
      window.registerTreeDataProvider('spoken.birds', {
        getChildren: item => item ? [] : ['Owl', 'Wren'],
        getTreeItem: label => ({ label, accessibilityInformation: label === 'Owl' ? { label: 'An owl' } : undefined }),
      });
      await window.showInformationMessage(JSON.stringify({ defaults, known, own: config.get('accessibility.dimUnfocused.opacity') }));
      await commands.executeCommand(id);
      await window.showInformationMessage('"said"');
    };`);
  const h = await launch(t, p, p.dir);
  assert.equal((await h.next('status')).spoken, '3 birds');
  assert.deepEqual(await h.message(), { defaults: expected, known: true, own: 0.5 });
  const request = await h.next('nativeCommand');
  assert.equal(request.id, 'editor.action.announceCursorPosition');
  h.result(request, null);
  assert.equal(await h.message(), 'said');
  h.send({ type: 'showContributedView', extensionId: 'local.spoken', viewId: 'spoken.birds', tree: true });
  let tree;
  while (!tree?.rows.length) ({ tree } = await h.next('tree'));
  assert.deepEqual(tree.rows.map(row => row.spoken), ['An owl', undefined]);
  await h.stop();
});
