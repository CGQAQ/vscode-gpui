import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

function run(t, p, activate) {
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'scm-settings', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), "const v = require('vscode'); exports.activate = " + activate.toString());
  return launch(t, p, p.dir);
}

test('settings of changed lines have the defaults of VS Code', async t => {
  const h = await run(t, project(t), async () => {
    const { diffDecorations, ...rest } = v.workspace.getConfiguration('scm');
    const names = Object.keys(rest).filter(name => name.startsWith('diffDecorations'));
    const defaults = Object.fromEntries(names.map(name => [name, v.workspace.getConfiguration('scm').inspect(name).defaultValue]));
    await v.window.showInformationMessage(JSON.stringify({ diffDecorations, ...defaults }));
  });
  assert.deepEqual(await h.message(), {
    diffDecorations: 'all', diffDecorationsGutterWidth: 3, diffDecorationsGutterVisibility: 'always',
    diffDecorationsGutterAction: 'diff', diffDecorationsGutterPattern: { added: false, modified: true },
    diffDecorationsIgnoreTrimWhitespace: 'false',
  });
  await h.stop();
});

test('settings of the Source Control view have the defaults of VS Code', async t => {
  const expected = {
    defaultViewMode: 'list', defaultViewSortKey: 'path', compactFolders: true, autoReveal: true,
    alwaysShowActions: false, alwaysShowRepositories: false, countBadge: 'all', providerCountBadge: 'hidden',
    showActionButton: true, inputMinLineCount: 1, inputMaxLineCount: 10, inputFontFamily: 'default', inputFontSize: 13,
    'repositories.sortOrder': 'discovery time', 'repositories.visible': 10,
    'graph.pageOnScroll': true, 'graph.pageSize': 50, 'graph.badges': 'filter',
    'graph.showIncomingChanges': true, 'graph.showOutgoingChanges': true,
    'workingSets.enabled': false, 'workingSets.default': 'current',
  };
  const p = project(t);
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(Object.keys(expected)));
  const h = await run(t, p, async () => {
    const config = v.workspace.getConfiguration('scm');
    const names = require('./names.json');
    const defaults = Object.fromEntries(names.map(name => [name, config.inspect(name)?.defaultValue]));
    await v.window.showInformationMessage(JSON.stringify(defaults));
  });
  assert.deepEqual(await h.message(), expected);
  await h.stop();
});

const commands = {
  'the comparison below changed lines': [
    'editor.action.dirtydiff.next', 'editor.action.dirtydiff.previous', 'closeQuickDiff', 'toggleQuickDiffWidgetFocus',
  ],
  'the Source Control view': [
    ...['setListViewMode', 'setTreeViewMode', 'setListViewModeNavigation', 'setTreeViewModeNavigation', 'setSortKey.name',
      'setSortKey.path', 'setSortKey.status', 'collapseAll', 'focusNextInput', 'focusPreviousInput',
      'focusNextResourceGroup', 'focusPreviousResourceGroup'].map(id => 'workbench.scm.action.' + id),
    ...['acceptInput', 'clearInput', 'clearValidation', 'viewNextCommit', 'viewPreviousCommit', 'forceViewNextCommit',
      'forceViewPreviousCommit'].map(id => 'scm.' + id),
  ],
  repositories: [
    'scm.setActiveProvider', 'scm.openInTerminal', 'scm.openInIntegratedTerminal',
    ...['discoveryTime', 'name', 'path'].map(key => 'workbench.scm.action.repositories.setSortKey.' + key),
  ],
  'the graph': [
    'workbench.scm.history.focus', 'git.copyCommitId', 'git.copyCommitMessage',
    ...['pickHistoryItemRefs', 'revealCurrentHistoryItem', 'refresh', 'setListViewMode', 'setTreeViewMode']
      .map(id => 'workbench.scm.action.graph.' + id),
  ],
};
for (const [name, ids] of Object.entries(commands)) {
  test('extensions find and run the commands of ' + name, async t => {
    const p = project(t);
    writeFileSync(join(p.dir, 'ids.json'), JSON.stringify(ids));
    const h = await run(t, p, async () => {
      const ids = require('./ids.json');
      const all = await v.commands.getCommands(true);
      await v.window.showInformationMessage(JSON.stringify(ids.filter(id => !all.includes(id))));
      for (const id of ids) await v.commands.executeCommand(id);
      await v.window.showInformationMessage(JSON.stringify('done'));
    });
    assert.deepEqual(await h.message(), []);
    for (const id of ids) {
      const request = await h.next('nativeCommand');
      assert.equal(request.id, id);
      h.result(request, null);
    }
    assert.equal(await h.message(), 'done');
    await h.stop();
  });
}
