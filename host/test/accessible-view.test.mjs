import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const hints = ['terminal', 'diffEditor', 'diffEditorActive', 'inlineCompletions', 'keybindingsEditor', 'walkthrough', 'notebook', 'hover',
  'notification', 'comments', 'debug', 'sourceControl', 'find', 'emptyEditorHint', 'multiDiffEditorFileList', 'releaseNotes'];
const ids = [
  ...['', 'AcceptInlineCompletion', 'DisableHint', 'GoToSymbol', 'Next', 'NextCodeBlock', 'Previous', 'PreviousCodeBlock'].map(name => 'editor.action.accessibleView' + name),
  ...['', 'ConfigureAssignedKeybindings', 'ConfigureKeybindings', 'OpenHelpLink'].map(name => 'editor.action.accessibilityHelp' + name),
  ...['decrease', 'increase'].map(name => `editor.action.${name}HoverVerbosityLevelFromAccessibleView`),
  ...['accessibleBufferGoToNextCommand', 'accessibleBufferGoToPreviousCommand', 'focusAccessibleBuffer',
    'scrollToBottomAccessibleView', 'scrollToTopAccessibleView'].map(name => 'workbench.action.terminal.' + name),
].sort();

test('the Accessible View has the defaults of VS Code and native commands', async t => {
  const expected = Object.fromEntries([
    ...hints.map(name => ['accessibility.verbosity.' + name, true]),
    ['accessibility.accessibleView.closeOnKeyPress', true], ['accessibility.hideAccessibleView', false],
    ['terminal.integrated.accessibleViewPreserveCursorPosition', false],
    ['terminal.integrated.accessibleViewFocusOnCommandExecution', false],
    ['editor.screenReaderAnnounceInlineSuggestion', true],
    ['accessibility.voice.speechLanguage', 'auto'], ['accessibility.voice.speechTimeout', 0],
    ['accessibility.voice.ignoreCodeBlocks', false],
  ]);
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify({
    'terminal.integrated.accessibleViewPreserveCursorPosition': 'always',
    '[steps]': { 'editor.screenReaderAnnounceInlineSuggestion': false },
  }));
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify({ ids, keys: Object.keys(expected) }));
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'reading', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { commands, window, workspace } = require('vscode');
    const { ids, keys } = require('./names.json');
    exports.activate = async () => {
      const config = workspace.getConfiguration();
      const defaults = Object.fromEntries(keys.map(name => [name, config.inspect(name).defaultValue]));
      const known = (await commands.getCommands(true)).filter(id => ids.includes(id)).sort();
      const steps = workspace.getConfiguration('editor', { languageId: 'steps' });
      await window.showInformationMessage(JSON.stringify({ defaults, known,
        own: config.get('terminal.integrated.accessibleViewPreserveCursorPosition'),
        steps: steps.get('screenReaderAnnounceInlineSuggestion') }));
      await commands.executeCommand('editor.action.accessibleView');
      await window.showInformationMessage('"shown"');
    };`);
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), { defaults: expected, known: ids, own: 'always', steps: false });
  const request = await h.next('nativeCommand');
  assert.equal(request.id, 'editor.action.accessibleView');
  h.result(request, null);
  assert.equal(await h.message(), 'shown');
  await h.stop();
});

for (const allowed of [true, false]) {
  test(`the help of an extension ${allowed ? 'comes with its views and editors' : 'needs the proposed part of the manifest'}`, async t => {
    const p = project(t), root = join(p.dir, 'rows');
    mkdirSync(root);
    writeFileSync(join(root, 'package.nls.json'), JSON.stringify({ rows: 'Add<keybinding:rows.add>.' }));
    writeFileSync(join(root, 'package.json'), JSON.stringify({
      name: 'rows', publisher: 'test', version: '1.0.0', engines: { vscode: '^1.100.0' },
      ...allowed && { enabledApiProposals: ['contribAccessibilityHelpContent'] },
      contributes: {
        views: { explorer: [
          { id: 'rows.list', name: 'Rows', accessibilityHelpContent: '%rows%' },
          { id: 'rows.odd', name: 'Odd', accessibilityHelpContent: 7 },
          { id: 'rows.plain', name: 'Plain' }] },
        customEditors: [
          { viewType: 'rows.board', displayName: 'Board', selector: [{ filenamePattern: '*.board' }], accessibilityHelpContent: 'Move it.' },
          { viewType: 'rows.card', displayName: 'Card', selector: [{ filenamePattern: '*.card' }] }],
      },
    }));
    const h = await launch(t, p, root);
    const { types } = await h.next('editorTypes');
    const editors = types.filter(({ id }) => id.startsWith('rows.')).map(({ id, help }) => [id, help]);
    assert.deepEqual(editors, [['rows.board', allowed ? 'Move it.' : undefined], ['rows.card', undefined]]);
    const { primary } = await h.next('secondaryViews');
    assert.deepEqual(primary.map(({ viewId, help }) => [viewId, help]), [
      ['rows.list', allowed ? 'Add<keybinding:rows.add>.' : undefined], ['rows.odd', undefined], ['rows.plain', undefined]]);
    await h.stop();
  });
}
