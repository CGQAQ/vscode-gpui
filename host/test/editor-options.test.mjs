import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

function run(t, p, activate) {
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'typography', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), "const v = require('vscode'); exports.activate = " + activate.toString());
  return launch(t, p, p.dir);
}

test('extensions discover and execute font zoom commands without modifying configured defaults', async t => {
  const h = await run(t, project(t), async () => {
    const names = ['fontSize', 'lineHeight', 'lineNumbers'];
    const settings = () => v.workspace.getConfiguration('editor');
    const defaults = names.map(name => settings().inspect(name).defaultValue);
    const commands = (await v.commands.getCommands(true)).filter(id => id.startsWith('editor.action.fontZoom')).sort();
    await v.window.showInformationMessage(JSON.stringify({ defaults, commands }));
    for (const id of commands) await v.commands.executeCommand(id);
    await v.window.showInformationMessage(JSON.stringify(names.map(name => settings().get(name))));
  });
  const commands = ['editor.action.fontZoomIn', 'editor.action.fontZoomOut', 'editor.action.fontZoomReset'];
  const defaults = [13, 0, 'on'];
  assert.deepEqual(await h.message(), { defaults, commands });
  for (const id of commands) assert.deepEqual(await h.next('editorZoom'), { type: 'editorZoom', id });
  assert.deepEqual(await h.message(), defaults);
  await h.stop();
});

test('extensions discover centered layout, read its settings and await the native toggle', async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({
    'workbench.editor.centeredLayoutAutoResize': false,
    'workbench.editor.centeredLayoutFixedWidth': true,
  }));
  const h = await run(t, p, async () => {
    const id = 'workbench.action.toggleCenteredLayout';
    const settings = v.workspace.getConfiguration('workbench.editor');
    const names = ['centeredLayoutAutoResize', 'centeredLayoutFixedWidth'];
    const available = (await v.commands.getCommands(true)).includes(id);
    const defaults = names.map(name => settings.inspect(name).defaultValue);
    const configured = names.map(name => settings.get(name));
    await v.window.showInformationMessage(JSON.stringify({ available, defaults, configured }));
    const results = [];
    for (let i = 0; i < 2; i++) {
      try { results.push((await v.commands.executeCommand(id)) === undefined); }
      catch (error) { results.push(error.message); }
    }
    await v.window.showInformationMessage(JSON.stringify(results));
  });
  assert.deepEqual(await h.message(), { available: true, defaults: [true, false], configured: [false, true] });
  for (const error of [null, 'Layout unavailable']) {
    const request = await h.next('layoutCommand');
    assert.equal(request.id, 'workbench.action.toggleCenteredLayout');
    h.result(request, error, !error);
  }
  assert.deepEqual(await h.message(), [true, 'Layout unavailable']);
  await h.stop();
});

test('extensions read the settings of tabs and groups', async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({
    'workbench.editor.splitSizing': 'distribute', '[markdown]': { 'workbench.editor.restoreViewState': false },
  }));
  const h = await run(t, p, async () => {
    const names = ['restoreViewState', 'sharedViewState', 'restoreEditors', 'splitSizing', 'dragToOpenWindow',
      'tabActionReserveSpace', 'titleScrollbarSizing', 'titleScrollbarVisibility', 'decorations.badges',
      'decorations.colors', 'alwaysShowEditorActions'];
    const settings = v.workspace.getConfiguration('workbench.editor');
    const defaults = names.map(name => settings.inspect(name).defaultValue);
    const markdown = v.workspace.getConfiguration('workbench.editor', { languageId: 'markdown' });
    await v.window.showInformationMessage(JSON.stringify({
      defaults, sizing: settings.get('splitSizing'), restores: [settings, markdown].map(s => s.get('restoreViewState')),
    }));
  });
  assert.deepEqual(await h.message(), {
    defaults: [true, false, true, 'auto', true, true, 'default', 'auto', true, true, false],
    sizing: 'distribute', restores: [true, false],
  });
  await h.stop();
});

test('extensions read the settings of the parts of the window', async t => {
  const h = await run(t, project(t), async () => {
    const names = ['sash.size', 'sash.hoverDelay', 'secondarySideBar.defaultVisibility',
      'secondarySideBar.forceMaximized', 'externalBrowser', 'hover.delay'];
    const settings = v.workspace.getConfiguration('workbench');
    const commands = (await v.commands.getCommands(true)).filter(id => /MaximizedAux|maximizeAux|restoreAux|LockedScrolling/.test(id));
    await v.window.showInformationMessage(JSON.stringify({ values: names.map(name => settings.get(name)), commands: commands.sort() }));
  });
  assert.deepEqual(await h.message(), {
    values: [4, 300, 'visibleInWorkspace', false, '', process.platform === 'darwin' ? 1500 : 500],
    commands: ['workbench.action.holdLockedScrolling', 'workbench.action.maximizeAuxiliaryBar',
      'workbench.action.restoreAuxiliaryBar', 'workbench.action.toggleLockedScrolling',
      'workbench.action.toggleMaximizedAuxiliaryBar'],
  });
  await h.stop();
});

test('extensions read Zen Mode settings and await its layout and tab commands', async t => {
  const h = await run(t, project(t), async () => {
    const settings = () => v.workspace.getConfiguration('zenMode');
    const defaults = v.workspace.getConfiguration().get('zenMode');
    await settings().update('hideLineNumbers', false);
    await settings().update('showTabs', 'single');
    const configured = [settings().get('hideLineNumbers'), settings().get('showTabs')];
    const commands = (await v.commands.getCommands(true)).filter(id =>
      id.startsWith('workbench.action.zen') || id === 'workbench.action.exitZenMode' || id === 'workbench.action.toggleZenMode').sort();
    await v.window.showInformationMessage(JSON.stringify({ defaults, configured, commands }));
    const results = [];
    for (const id of commands) {
      try { results.push((await v.commands.executeCommand(id)) === undefined); }
      catch (error) { results.push(error.message); }
    }
    await v.window.showInformationMessage(JSON.stringify(results));
  });
  const defaults = {
    fullScreen: true, centerLayout: true, showTabs: 'multiple', hideStatusBar: true,
    hideActivityBar: true, hideLineNumbers: true, restore: true, silentNotifications: true,
  };
  const commands = [
    'workbench.action.exitZenMode', 'workbench.action.toggleZenMode', 'workbench.action.zenHideEditorTabs',
    'workbench.action.zenShowEditorTab', 'workbench.action.zenShowMultipleEditorTabs',
  ];
  assert.deepEqual(await h.message(), { defaults, configured: [false, 'single'], commands });
  for (const id of commands) {
    const request = await h.next('layoutCommand');
    assert.equal(request.id, id);
    if (id === 'workbench.action.zenHideEditorTabs') h.result(request, 'Settings are read-only', false);
    else h.result(request, null);
  }
  assert.deepEqual(await h.message(), [true, true, 'Settings are read-only', true, true]);
  await h.stop();
});

test('minimap and sticky scroll expose editor defaults and await native commands', async t => {
  const h = await run(t, project(t), async () => {
    const config = v.workspace.getConfiguration('editor');
    const defaults = ['minimap.enabled', 'minimap.side', 'minimap.maxColumn',
      'stickyScroll.enabled', 'stickyScroll.defaultModel'].map(key => config.inspect(key).defaultValue);
    const commands = (await v.commands.getCommands(true)).filter(id =>
      id === 'editor.action.toggleMinimap' || id === 'editor.action.focusStickyScroll').sort();
    await v.window.showInformationMessage(JSON.stringify({ defaults, commands }));
    const results = [];
    for (const id of commands) {
      try { results.push((await v.commands.executeCommand(id)) === undefined); }
      catch (error) { results.push(error.message); }
    }
    await v.window.showInformationMessage(JSON.stringify(results));
  });
  const commands = ['editor.action.focusStickyScroll', 'editor.action.toggleMinimap'];
  assert.deepEqual(await h.message(), { defaults: [true, 'right', 120, true, 'outlineModel'], commands });
  for (const id of commands) {
    const request = await h.next('editorViewCommand');
    assert.equal(request.id, id);
    if (id === commands[0]) h.result(request, null);
    else h.result(request, 'Settings are read-only', false);
  }
  assert.deepEqual(await h.message(), [true, 'Settings are read-only']);
  await h.stop();
});

test('inline suggestions and dropped files have the defaults of VS Code and commands for a break', async t => {
  const expected = {
    'inlineSuggest.enabled': true, 'inlineSuggest.showToolbar': 'onHover', 'inlineSuggest.minShowDelay': 0,
    'inlineSuggest.suppressInSnippetMode': true, 'inlineSuggest.experimental.suppressInlineSuggestions': '', 'inlineSuggest.experimental.showOnSuggestConflict': 'never',
    'inlineSuggest.fontFamily': 'default',
    'dropIntoEditor.enabled': true, 'dropIntoEditor.showDropSelector': 'afterDrop', 'dropIntoEditor.preferences': [],
    'pasteAs.enabled': true, 'pasteAs.showPasteSelector': 'afterPaste', 'pasteAs.preferences': [],
  };
  const p = project(t);
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(Object.keys(expected)));
  const h = await run(t, p, async context => {
    const config = v.workspace.getConfiguration('editor');
    const names = require(context.asAbsolutePath('names.json'));
    const defaults = Object.fromEntries(names.map(name => [name, config.inspect(name).defaultValue]));
    await v.window.showInformationMessage(JSON.stringify(defaults));
    const run = (name, ...args) => v.commands.executeCommand('editor.action.inlineSuggest.' + name, ...args);
    run('snooze', 30);
    run('cancelSnooze');
    run('toggleAlwaysShowToolbar');
  });
  assert.deepEqual(await h.message(), expected);
  const calls = [];
  for (let i = 0; i < 3; ++i) calls.push(await h.next('nativeCommand'));
  assert.deepEqual(calls.map(call => call.id.split('.').at(-1)), ['snooze', 'cancelSnooze', 'toggleAlwaysShowToolbar']);
  assert.equal(calls[0].arg, 30);
  await h.stop();
});

test('names in the minimap, unusual line ends, wrapping and the hint in new files have the defaults of VS Code', async t => {
  const expected = {
    'editor.minimap.autohide': 'none', 'editor.minimap.showRegionSectionHeaders': true, 'editor.minimap.showMarkSectionHeaders': true,
    'editor.minimap.markSectionHeaderRegex': '\\bMARK:\\s*(?<separator>\\-?)\\s*(?<label>.*)$',
    'editor.minimap.sectionHeaderFontSize': 9, 'editor.minimap.sectionHeaderLetterSpacing': 1,
    'editor.unusualLineTerminators': 'prompt', 'workbench.editor.empty.hint': 'text',
    'workbench.settings.editor': 'ui', 'workbench.settings.openDefaultSettings': false,
    'workbench.settings.useSplitJSON': false, 'workbench.settings.openDefaultKeybindings': false,
    'workbench.settings.alwaysShowAdvancedSettings': false,
    'workbench.editor.languageDetection': true, 'workbench.editor.historyBasedLanguageDetection': true,
    'workbench.editor.preferHistoryBasedLanguageDetection': false,
    'workbench.editor.languageDetectionHints': { untitledEditors: true, notebookEditors: true },
    'editor.maxTokenizationLineLength': 20000, 'editor.largeFileOptimizations': true,
    'editor.wordWrap': 'off', 'editor.wordWrapColumn': 80, 'editor.wordSegmenterLocales': [], 'editor.wordWrapIndicator': false, 'editor.wrappingIndent': 'same',
    'editor.defaultColorDecorators': 'auto',
  };
  const p = project(t);
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(Object.keys(expected)));
  const h = await run(t, p, async context => {
    const config = v.workspace.getConfiguration();
    const names = require(context.asAbsolutePath('names.json'));
    const defaults = Object.fromEntries(names.map(name => [name, config.inspect(name).defaultValue]));
    await v.window.showInformationMessage(JSON.stringify(defaults));
    v.commands.executeCommand('editor.action.hideEmptyEditorHint');
  });
  assert.deepEqual(await h.message(), expected);
  assert.equal((await h.next('nativeCommand')).id, 'editor.action.hideEmptyEditorHint');
  await h.stop();
});

test('AltGr is no shortcut until the setting says so', { skip: process.platform !== 'win32' }, async t => {
  const h = await run(t, project(t), async () => {
    const { defaultValue } = v.workspace.getConfiguration('keyboard').inspect('mapAltGrToCtrlAlt');
    await v.window.showInformationMessage(String(defaultValue));
  });
  assert.equal(await h.message(), false);
  await h.stop();
});

test('settings that once had no row have the defaults of VS Code', async t => {
  const keys = ['editor.folding', 'editor.foldingStrategy', 'editor.foldingMaximumRegions', 'editor.indentSize',
    'editor.semanticHighlighting.enabled', 'files.associations', 'files.defaultLanguage', 'files.autoGuessEncoding',
    'files.candidateGuessEncodings', 'http.proxy', 'http.noProxy', 'http.proxySupport', 'http.proxyAuthorization',
    'http.proxyKerberosServicePrincipal', 'notebook.showCellStatusBar', 'search.followSymlinks',
    'remote.autoForwardPorts', 'remote.autoForwardPortsFallback', 'remote.autoForwardPortsSource', 'remote.forwardOnOpen', 'remote.localPortHost',
    'remote.restoreForwardedPorts',
    'terminal.integrated.drawBoldTextInBrightColors', 'workbench.externalUriOpeners'];
  const file = join(import.meta.dirname, '..', 'dist', 'schemas', 'all-settings.json');
  const known = JSON.parse(readFileSync(file, 'utf8'));
  const p = project(t);
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(keys));
  const h = await run(t, p, async context => {
    const names = require(context.asAbsolutePath('names.json'));
    const config = v.workspace.getConfiguration();
    await v.window.showInformationMessage(JSON.stringify(names.map(name => [name, config.inspect(name).defaultValue])));
  });
  assert.deepEqual(await h.message(), keys.map(key => [key, known[key].default]));
  await h.stop();
});

test('typing settings have the defaults of VS Code', async t => {
  const expected = {
    autoIndent: 'full', autoClosingBrackets: 'languageDefined', autoClosingQuotes: 'languageDefined',
    autoClosingComments: 'languageDefined', autoClosingOvertype: 'auto', autoClosingDelete: 'auto',
    autoSurround: 'languageDefined', useTabStops: true, stickyTabStops: false,
    tabFocusMode: false, trimAutoWhitespace: true, trimWhitespaceOnDelete: false,
    linkedEditing: false, renameOnType: false,
  };
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({ '[plaintext]': { 'editor.autoClosingDelete': 'always' } }));
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(Object.keys(expected)));
  const h = await run(t, p, async context => {
    const names = require(context.asAbsolutePath('names.json'));
    const config = v.workspace.getConfiguration('editor');
    const defaults = Object.fromEntries(names.map(name => [name, config.inspect(name).defaultValue]));
    const plain = v.workspace.getConfiguration('editor', { languageId: 'plaintext' });
    const own = names.filter(name => plain.get(name) !== defaults[name]);
    await v.window.showInformationMessage(JSON.stringify({ defaults, own }));
  });
  assert.deepEqual(await h.message(), { defaults: expected, own: ['autoClosingDelete'] });
  await h.stop();
});

test('hover, lightbulb and inlay hint settings have the defaults of VS Code', async t => {
  const expected = {
    'hover.enabled': 'on', 'hover.delay': 300, 'hover.hidingDelay': 300, 'hover.sticky': true, 'hover.above': true,
    'hover.showLongLineWarning': true, 'lightbulb.enabled': 'onCode',
    'inlayHints.maximumLength': 43, 'inlayHints.padding': false,
  };
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({ '[plaintext]': { 'editor.hover.delay': 50 } }));
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(Object.keys(expected)));
  const h = await run(t, p, async context => {
    const names = require(context.asAbsolutePath('names.json'));
    const config = v.workspace.getConfiguration('editor');
    const defaults = Object.fromEntries(names.map(name => [name, config.inspect(name).defaultValue]));
    const plain = v.workspace.getConfiguration('editor', { languageId: 'plaintext' });
    const own = names.filter(name => plain.get(name) !== defaults[name]);
    await v.window.showInformationMessage(JSON.stringify({ defaults, own }));
  });
  assert.deepEqual(await h.message(), { defaults: expected, own: ['hover.delay'] });
  await h.stop();
});

test('control characters have a label by default and a command that turns it off', async t => {
  const h = await run(t, project(t), async () => {
    const value = v.workspace.getConfiguration('editor').inspect('renderControlCharacters').defaultValue;
    const id = 'editor.action.toggleRenderControlCharacter';
    const known = (await v.commands.getCommands(true)).includes(id);
    await v.window.showInformationMessage(JSON.stringify({ value, known }));
    v.commands.executeCommand(id);
  });
  assert.deepEqual(await h.message(), { value: true, known: true });
  assert.equal((await h.next('nativeCommand')).id, 'editor.action.toggleRenderControlCharacter');
  await h.stop();
});

test('settings for unusual characters have the defaults of VS Code and native commands', async t => {
  const expected = {
    nonBasicASCII: 'inUntrustedWorkspace', invisibleCharacters: true, ambiguousCharacters: true,
    includeComments: 'inUntrustedWorkspace', includeStrings: true, allowedCharacters: {},
    allowedLocales: { _os: true, _vscode: true },
  };
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({
    '[plaintext]': { 'editor.unicodeHighlight.ambiguousCharacters': false, 'editor.unicodeHighlight.allowedLocales': { ru: true } },
  }));
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(Object.keys(expected)));
  const h = await run(t, p, async context => {
    const names = require(context.asAbsolutePath('names.json'));
    const config = v.workspace.getConfiguration('editor.unicodeHighlight');
    const defaults = Object.fromEntries(names.map(name => [name, config.inspect(name).defaultValue]));
    const plain = v.workspace.getConfiguration('editor.unicodeHighlight', { languageId: 'plaintext' });
    const own = [plain.get('ambiguousCharacters'), plain.get('allowedLocales')];
    const commands = (await v.commands.getCommands(true)).filter(id => id.startsWith('editor.action.unicodeHighlight.'));
    await v.window.showInformationMessage(JSON.stringify({ defaults, own, commands: commands.length }));
    v.commands.executeCommand('editor.action.unicodeHighlight.showExcludeOptions', { codePoint: 1072 });
  });
  assert.deepEqual(await h.message(), {
    defaults: expected, own: [false, { _os: true, _vscode: true, ru: true }], commands: 6,
  });
  const request = await h.next('nativeCommand');
  assert.equal(request.id, 'editor.action.unicodeHighlight.showExcludeOptions');
  await h.stop();
});

test('copy and paste settings have the defaults of VS Code', async t => {
  const expected = {
    emptySelectionClipboard: true, copyWithSyntaxHighlighting: true, selectionClipboard: true, multiCursorPaste: 'spread', autoIndentOnPaste: false, autoIndentOnPasteWithinString: true,
    formatOnPaste: false,
  };
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({ '[plaintext]': { 'editor.multiCursorPaste': 'full' } }));
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(Object.keys(expected)));
  const h = await run(t, p, async context => {
    const names = require(context.asAbsolutePath('names.json'));
    const config = v.workspace.getConfiguration('editor');
    const defaults = Object.fromEntries(names.map(name => [name, config.inspect(name).defaultValue]));
    const plain = v.workspace.getConfiguration('editor', { languageId: 'plaintext' });
    const own = names.filter(name => plain.get(name) !== defaults[name]);
    await v.window.showInformationMessage(JSON.stringify({ defaults, own }));
  });
  assert.deepEqual(await h.message(), { defaults: expected, own: ['multiCursorPaste'] });
  await h.stop();
});

test('comparisons have the settings and commands of VS Code', async t => {
  const expected = {
    renderSideBySide: true, renderSideBySideInlineBreakpoint: 900, useInlineViewWhenSpaceIsLimited: true,
    ignoreTrimWhitespace: true, 'hideUnchangedRegions.enabled': false, 'hideUnchangedRegions.contextLineCount': 3,
    'hideUnchangedRegions.minimumLineCount': 3, 'hideUnchangedRegions.revealLineCount': 20, wordWrap: 'inherit',
    renderIndicators: true, renderMarginRevertIcon: true, renderGutterMenu: true, hideOriginalLineNumbers: null,
    diffAlgorithm: 'advanced', maxComputationTime: 5000, maxFileSize: 50,
    'experimental.showMoves': false, 'experimental.showEmptyDecorations': true,
    'experimental.useTrueInlineView': false, codeLens: false,
  };
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({
    '[plaintext]': { 'diffEditor.ignoreTrimWhitespace': false, 'diffEditor.wordWrap': 'on' },
  }));
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(Object.keys(expected)));
  const h = await run(t, p, async context => {
    const names = require(context.asAbsolutePath('names.json'));
    const config = v.workspace.getConfiguration('diffEditor');
    const defaults = Object.fromEntries(names.map(name => [name, config.inspect(name).defaultValue]));
    const plain = v.workspace.getConfiguration('diffEditor', { languageId: 'plaintext' });
    const own = names.filter(name => plain.get(name) !== defaults[name]);
    const ids = ['toggle.diff.renderSideBySide', 'toggle.diff.ignoreTrimWhitespace',
      'diffEditor.toggleCollapseUnchangedRegions', 'diffEditor.revert', 'diffEditor.switchSide',
      'workbench.action.compareEditor.nextChange', 'workbench.action.compareEditor.swapSides'];
    const commands = new Set(await v.commands.getCommands());
    await v.commands.executeCommand('toggle.diff.renderSideBySide');
    await v.window.showInformationMessage(JSON.stringify({ defaults, own, missing: ids.filter(id => !commands.has(id)) }));
  });
  const request = await h.next('nativeCommand');
  assert.equal(request.id, 'toggle.diff.renderSideBySide');
  h.result(request);
  assert.deepEqual(await h.message(), { defaults: expected, own: ['ignoreTrimWhitespace', 'wordWrap'], missing: [] });
  await h.stop();
});

test('settings for finding in an editor have the defaults of VS Code', async t => {
  const expected = {
    'find.seedSearchStringFromSelection': 'always', 'find.findOnType': true, 'find.cursorMoveOnType': true,
    'find.autoFindInSelection': 'never', 'find.loop': true, 'find.closeOnResult': false, 'find.addExtraSpaceOnTop': true,
    'find.globalFindClipboard': false, 'find.history': 'workspace', 'find.replaceHistory': 'workspace',
  };
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({
    '[plaintext]': { 'editor.find.loop': false, 'editor.find.autoFindInSelection': 'multiline' },
  }));
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(Object.keys(expected)));
  const h = await run(t, p, async context => {
    const names = require(context.asAbsolutePath('names.json'));
    const config = v.workspace.getConfiguration('editor');
    const defaults = Object.fromEntries(names.map(name => [name, config.inspect(name).defaultValue]));
    const plain = v.workspace.getConfiguration('editor', { languageId: 'plaintext' });
    const own = names.filter(name => plain.get(name) !== defaults[name]);
    await v.window.showInformationMessage(JSON.stringify({ defaults, own }));
    await v.commands.executeCommand('editor.actions.findWithArgs', { searchString: 'a.c', isRegex: true });
  });
  assert.deepEqual(await h.message(), { defaults: expected, own: ['find.autoFindInSelection', 'find.loop'] });
  const { id, arg, requestId } = await h.next('nativeCommand');
  assert.deepEqual({ id, arg }, { id: 'editor.actions.findWithArgs', arg: { searchString: 'a.c', isRegex: true } });
  h.result({ requestId });
  await h.stop();
});

test('single settings of several parts have the defaults of VS Code', async t => {
  const mac = process.platform === 'darwin';
  const expected = {
    'editor.inertialScroll': false, 'comments.thread.experimental.style': 'inline',
    'workbench.commandPalette.experimental.suggestCommands': false, 'search.experimental.useIgnoreFilesInFindFiles': false,
    ...(mac ? { 'window.nativeFullScreen': true, 'window.clickThroughInactive': true, 'search.globalFindClipboard': false } : {}),
  };
  const p = project(t);
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(Object.keys(expected)));
  const h = await run(t, p, async context => {
    const config = v.workspace.getConfiguration();
    const names = require(context.asAbsolutePath('names.json'));
    const defaults = Object.fromEntries(names.map(name => [name, config.inspect(name).defaultValue]));
    const all = await v.commands.getCommands();
    const commands = ['editor.action.startDebugTextMate', 'jumpToPrevSnippetPlaceholder', 'quickInput.toggleHover',
      'workbench.action.files.newMarkdownDocumentFromNewTabButton', 'workbench.output.action.switchBetweenOutputs'];
    await v.window.showInformationMessage(JSON.stringify({ defaults, missing: commands.filter(id => !all.includes(id)) }));
  });
  assert.deepEqual(await h.message(), { defaults: expected, missing: [] });
  await h.stop();
});

test('local history has the settings and commands of VS Code', async t => {
  const expected = { enabled: true, maxFileSize: 256, maxFileEntries: 50, exclude: {}, mergeWindow: 10 };
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({ 'workbench.localHistory.mergeWindow': 3 }));
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(Object.keys(expected)));
  const h = await run(t, p, async context => {
    const names = require(context.asAbsolutePath('names.json'));
    const config = v.workspace.getConfiguration('workbench.localHistory', v.workspace.workspaceFolders[0].uri);
    const defaults = Object.fromEntries(names.map(name => [name, config.inspect(name).defaultValue]));
    const ids = ['create', 'restoreViaPicker', 'restoreViaEditor', 'compareWithFile', 'compareWithPrevious',
      'compareWithSelected', 'selectForCompare', 'open', 'restore', 'revealInOS', 'rename', 'delete', 'deleteAll']
      .map(name => 'workbench.action.localHistory.' + name);
    const commands = new Set(await v.commands.getCommands());
    await v.commands.executeCommand('workbench.action.localHistory.create');
    await v.window.showInformationMessage(JSON.stringify({ defaults, window: config.get('mergeWindow'),
      missing: [...ids, 'timeline.compareSelected'].filter(id => !commands.has(id)) }));
  });
  const request = await h.next('nativeCommand');
  assert.equal(request.id, 'workbench.action.localHistory.create');
  h.result(request);
  assert.deepEqual(await h.message(), { defaults: expected, window: 3, missing: [] });
  await h.stop();
});

test('settings of the Extensions view are quiet by default', async t => {
  const h = await run(t, project(t), async () => {
    const config = v.workspace.getConfiguration('extensions');
    const names = [
      'autoCheckUpdates', 'closeExtensionDetailsOnViewChange', 'ignoreRecommendations', 'showRecommendationsOnlyOnDemand',
      'autoUpdate', 'autoUpdateDelay', 'confirmedUriHandlerExtensionIds',
      'supportNodeGlobalNavigator', 'experimental.deferredStartupFinishedActivation', 'webWorker', 'experimental.affinity',
      'supportVirtualWorkspaces', 'supportUntrustedWorkspaces',
      'allowed', 'verifySignature', 'requestTimeout', 'autoRestart', 'experimental.issueQuickAccess',
    ];
    await v.window.showInformationMessage(JSON.stringify(names.map(name => config.inspect(name).defaultValue)));
  });
  assert.deepEqual(await h.message(), [false, false, false, false, 'off', 12, [], false, false, 'auto', {}, {}, {},
    '*', true, 60000, false, true]);
});

test('the app only looks for a new version when somebody asks it to', async t => {
  const h = await run(t, project(t), async () => {
    const config = v.workspace.getConfiguration('update');
    const names = ['mode', 'enableWindowsBackgroundUpdates', 'titleBar', 'showReleaseNotes', 'showPostInstallInfo',
      'showOutdatedBuildReminder'];
    const commands = await v.commands.getCommands();
    const ids = ['checkForUpdate', 'downloadUpdate', 'installUpdate', 'restartToUpdate', 'check', 'downloadNow', 'install',
      'restart', 'showUpdateReleaseNotes', 'showCurrentReleaseNotes', 'showUpdateInfo'].map(id => 'update.' + id);
    await v.window.showInformationMessage(JSON.stringify([
      names.map(name => config.inspect(name).defaultValue),
      [...ids, 'workbench.action.download', 'workbench.actions.updateIndicator'].filter(id => !commands.includes(id)),
    ]));
  });
  assert.deepEqual(await h.message(), [['manual', true, true, true, false, true], []]);
});

test('reports about the app go to its own repository, unless the user names others', async t => {
  const h = await run(t, project(t), async () => {
    const config = v.workspace.getConfiguration('issueReporter');
    const names = ['additionalRepositories', 'wizard.layout', 'wizard.openLocation', 'wizard.fullWorkspaceScan'];
    const commands = await v.commands.getCommands();
    await v.window.showInformationMessage(JSON.stringify([
      names.map(name => config.inspect(name).defaultValue),
      commands.includes('workbench.action.issueReporter.captureScreenshot'),
    ]));
  });
  assert.deepEqual(await h.message(), [[[], 'detailed', 'window', true], true]);
});

test('Search Editors have the settings and commands of VS Code', async t => {
  const expected = { singleClickBehaviour: 'default', doubleClickBehaviour: 'goToLocation', focusResultsOnSearch: false,
    reusePriorSearchConfiguration: false, defaultNumberOfContextLines: 1 };
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({ 'search.searchEditor.defaultNumberOfContextLines': null }));
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(Object.keys(expected)));
  const h = await run(t, p, async context => {
    const names = require(context.asAbsolutePath('names.json'));
    const config = v.workspace.getConfiguration('search.searchEditor');
    const defaults = Object.fromEntries(names.map(name => [name, config.inspect(name).defaultValue]));
    const ids = ['search.action.openNewEditor', 'search.action.openEditor', 'search.action.openNewEditorToSide',
      'search.action.openInEditor', 'rerunSearchEditorSearch', 'toggleSearchEditorContextLines', 'selectAllSearchEditorMatches'];
    const commands = new Set(await v.commands.getCommands());
    await v.commands.executeCommand('search.action.openNewEditor', { query: 'a', filesToInclude: '${relativeFileDirname}' });
    await v.window.showInformationMessage(JSON.stringify({ defaults, lines: config.get('defaultNumberOfContextLines'),
      missing: ids.filter(id => !commands.has(id)) }));
  });
  const request = await h.next('nativeCommand');
  assert.equal(request.id, 'search.action.openNewEditor');
  assert.deepEqual(request.arg, { query: 'a', filesToInclude: '${relativeFileDirname}' });
  h.result(request);
  assert.deepEqual(await h.message(), { defaults: expected, lines: null, missing: [] });
});

test('merges have two settings and commands of VS Code', async t => {
  const p = project(t);
  const h = await run(t, p, async () => {
    const config = v.workspace.getConfiguration('mergeEditor');
    const commands = new Set(await v.commands.getCommands());
    const ids = ['merge.openBaseEditor', 'merge.openResult', 'mergeEditor.resetCloseWithConflictsChoice'];
    await v.commands.executeCommand('mergeEditor.resetCloseWithConflictsChoice');
    await v.window.showInformationMessage(JSON.stringify({
      algorithm: config.inspect('diffAlgorithm').defaultValue, deletions: config.get('showDeletionMarkers'),
      missing: ids.filter(id => !commands.has(id)),
    }));
  });
  const request = await h.next('nativeCommand');
  assert.equal(request.id, 'mergeEditor.resetCloseWithConflictsChoice');
  h.result(request);
  assert.deepEqual(await h.message(), { algorithm: 'advanced', deletions: true, missing: [] });
  await h.stop();
});

test('extensions know the setting and the commands of snippets', async t => {
  const p = project(t);
  const h = await run(t, p, async () => {
    const ids = ['workbench.action.openSnippets', 'workbench.action.populateFileFromSnippet',
      'editor.action.surroundWithSnippet', 'editor.action.showSnippets', 'editor.action.insertSnippet'];
    const commands = new Set(await v.commands.getCommands());
    const missing = ids.filter(id => !commands.has(id));
    const enabled = v.workspace.getConfiguration('editor').inspect('snippets.codeActions.enabled').defaultValue;
    await v.window.showInformationMessage(JSON.stringify({ missing, enabled }));
    await v.commands.executeCommand('workbench.action.openSnippets');
  });
  assert.deepEqual(await h.message(), { missing: [], enabled: true });
  const request = await h.next('nativeCommand');
  assert.equal(request.id, 'workbench.action.openSnippets');
  h.result(request);
  await h.stop();
});

test('selection and mouse settings have the defaults of VS Code and two native commands', async t => {
  const expected = {
    multiCursorModifier: 'alt', multiCursorLimit: 10000, columnSelection: false, dragAndDrop: true,
    mouseMiddleClickAction: 'default', scrollOnMiddleClick: false, doubleClickSelectsBlock: true, roundedSelection: true,
    selectionHighlight: true, selectionHighlightMaxLength: 200, selectionHighlightMultiline: false,
    selectedTextMatchMode: 'findOptions', 'smartSelect.selectLeadingAndTrailingWhitespace': true, 'smartSelect.selectSubwords': true,
  };
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({
    '[plaintext]': { 'editor.multiCursorModifier': 'ctrlCmd', 'editor.smartSelect.selectSubwords': false },
  }));
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(Object.keys(expected)));
  const h = await run(t, p, async context => {
    const names = require(context.asAbsolutePath('names.json'));
    const config = v.workspace.getConfiguration('editor');
    const defaults = Object.fromEntries(names.map(name => [name, config.inspect(name).defaultValue]));
    const plain = v.workspace.getConfiguration('editor', { languageId: 'plaintext' });
    const own = names.filter(name => plain.get(name) !== defaults[name]);
    const ids = ['editor.action.toggleColumnSelection', 'workbench.action.toggleMultiCursorModifier'];
    const commands = (await v.commands.getCommands(true)).filter(id => ids.includes(id)).sort();
    await v.window.showInformationMessage(JSON.stringify({ defaults, own, commands }));
    const results = [];
    for (const id of commands) {
      try { results.push((await v.commands.executeCommand(id)) === undefined); }
      catch (error) { results.push(error.message); }
    }
    await v.window.showInformationMessage(JSON.stringify(results));
  });
  const commands = ['editor.action.toggleColumnSelection', 'workbench.action.toggleMultiCursorModifier'];
  const own = ['multiCursorModifier', 'smartSelect.selectSubwords'];
  assert.deepEqual(await h.message(), { defaults: expected, own, commands });
  for (const id of commands) {
    const request = await h.next('editorViewCommand');
    assert.equal(request.id, id);
    if (id === commands[0]) h.result(request, null);
    else h.result(request, 'Settings are read-only', false);
  }
  assert.deepEqual(await h.message(), [true, 'Settings are read-only']);
  await h.stop();
});

test('settings for definitions and the peek view have the defaults of VS Code and native commands', async t => {
  const expected = {
    'gotoLocation.multiple': null, 'gotoLocation.multipleDefinitions': 'peek', 'gotoLocation.multipleTypeDefinitions': 'peek',
    'gotoLocation.multipleDeclarations': 'peek', 'gotoLocation.multipleImplementations': 'peek', 'gotoLocation.multipleReferences': 'peek',
    'gotoLocation.alternativeDefinitionCommand': 'editor.action.goToReferences',
    'gotoLocation.alternativeTypeDefinitionCommand': 'editor.action.goToReferences',
    'gotoLocation.alternativeDeclarationCommand': 'editor.action.goToReferences',
    'gotoLocation.alternativeImplementationCommand': '', 'gotoLocation.alternativeReferenceCommand': '',
    definitionLinkOpensInPeek: false, stablePeek: false, peekWidgetDefaultFocus: 'tree',
  };
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({
    '[plaintext]': { 'editor.gotoLocation.multipleReferences': 'goto', 'editor.stablePeek': true },
  }));
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(Object.keys(expected)));
  const h = await run(t, p, async context => {
    const names = require(context.asAbsolutePath('names.json'));
    const config = v.workspace.getConfiguration('editor');
    const defaults = Object.fromEntries(names.map(name => [name, config.inspect(name).defaultValue]));
    const plain = v.workspace.getConfiguration('editor', { languageId: 'plaintext' });
    const own = names.filter(name => plain.get(name) !== defaults[name]);
    const ids = ['editor.action.peekDefinition', 'editor.action.revealDefinitionAside', 'editor.action.referenceSearch.trigger',
      'editor.gotoNextSymbolFromResult', 'goToNextReference', 'togglePeekWidgetFocus'];
    const all = await v.commands.getCommands(true);
    await v.window.showInformationMessage(JSON.stringify({ defaults, own, missing: ids.filter(id => !all.includes(id)) }));
  });
  const own = ['gotoLocation.multipleReferences', 'stablePeek'];
  assert.deepEqual(await h.message(), { defaults: expected, own, missing: [] });
  await h.stop();
});

test('notebook settings have the defaults of VS Code', async t => {
  const expected = {
    lineNumbers: 'off', insertToolbarLocation: 'both', globalToolbar: true, cellToolbarLocation: { default: 'right' },
    globalToolbarShowLabel: 'always', 'experimental.insertToolbarAlignment': 'center', 'experimental.openGettingStarted': false,
    consolidatedRunButton: false, 'navigation.allowNavigateToSurroundingCells': true,
    'scrolling.revealNextCellOnExecute': 'fullCell', 'output.textLineLimit': 30, 'output.scrolling': false,
    'output.wordWrap': false, 'output.linkifyFilePaths': true, 'output.minimalErrorRendering': false,
    consolidatedOutputButton: true, displayOrder: [], confirmDeleteRunningCell: true,
    undoRedoPerCell: true, 'multiCursor.enabled': false, cellFailureDiagnostics: true, 'backup.sizeLimit': 10000,
    cellToolbarVisibility: 'click', showFoldingControls: 'mouseover', cellFocusIndicator: 'gutter', compactView: true,
    dragAndDropEnabled: true, cellExecutionTimeVerbosity: 'default',
    'diff.enablePreview': true, 'diff.overviewRuler': false,
    'diff.ignoreMetadata': false, 'diff.ignoreOutputs': false, 'diff.experimental.toggleInline': false,
    'outline.showMarkdownHeadersOnly': true, 'outline.showCodeCells': false, 'outline.showCodeCellSymbols': true,
    'breadcrumbs.showCodeCells': true, 'gotoSymbols.showAllSymbols': true, 'stickyScroll.enabled': false, 'stickyScroll.mode': 'indented',
    defaultFormatter: null, 'formatOnSave.enabled': false, formatOnCellExecution: false, insertFinalNewline: false,
    codeActionsOnSave: {}, editorOptionsCustomizations: {},
    'find.filters': { markupSource: true, markupPreview: true, codeSource: true, codeOutput: true },
  };
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({
    'notebook.lineNumbers': 'on', 'notebook.cellToolbarLocation': { 'jupyter-notebook': 'left' },
  }));
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(Object.keys(expected)));
  const h = await run(t, p, async context => {
    const names = require(context.asAbsolutePath('names.json'));
    const config = v.workspace.getConfiguration('notebook');
    const defaults = Object.fromEntries(names.map(name => [name, config.inspect(name).defaultValue]));
    const now = [config.get('lineNumbers'), config.get('cellToolbarLocation')];
    await v.window.showInformationMessage(JSON.stringify({ defaults, now }));
  });
  const now = ['on', { default: 'right', 'jupyter-notebook': 'left' }];
  assert.deepEqual(await h.message(), { defaults: expected, now });
  await h.stop();
});

test('interactive windows have the settings of VS Code', async t => {
  const expected = { alwaysScrollOnNewCell: true, promptToSaveOnClose: false, executeWithShiftEnter: false,
    showExecutionHint: true, collapseCellInputCode: 'fromEditor' };
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({ 'interactiveWindow.executeWithShiftEnter': true }));
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(Object.keys(expected)));
  const h = await run(t, p, async context => {
    const names = require(context.asAbsolutePath('names.json'));
    const config = v.workspace.getConfiguration('interactiveWindow');
    const defaults = Object.fromEntries(names.map(name => [name, config.inspect(name).defaultValue]));
    await v.window.showInformationMessage(JSON.stringify({ defaults, now: config.get('executeWithShiftEnter') }));
  });
  assert.deepEqual(await h.message(), { defaults: expected, now: true });
  await h.stop();
});

test('extensions read what a screen reader does in REPLs', async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({ 'accessibility.replEditor.autoFocusReplExecution': 'none' }));
  const h = await run(t, p, async () => {
    const config = v.workspace.getConfiguration('accessibility');
    const names = ['replEditor.readLastExecutionOutput', 'replEditor.autoFocusReplExecution', 'verbosity.replEditor'];
    await v.window.showInformationMessage(JSON.stringify(names.map(name => [config.inspect(name).defaultValue, config.get(name)])));
  });
  assert.deepEqual(await h.message(), [[true, true], ['input', 'none'], [true, true]]);
  await h.stop();
});

test('extensions read whether variables of notebooks are shown', async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({ 'notebook.inlineValues': 'auto' }));
  const h = await run(t, p, async () => {
    const config = v.workspace.getConfiguration('notebook');
    await v.window.showInformationMessage(JSON.stringify(['variablesView', 'inlineValues']
      .map(name => [config.inspect(name).defaultValue, config.get(name)])));
  });
  assert.deepEqual(await h.message(), [[false, false], ['off', 'auto']]);
  await h.stop();
});

test('whitespace commands await native settings writes and propagate failed updates', async t => {
  const h = await run(t, project(t), async () => {
    const config = v.workspace.getConfiguration('editor');
    const defaults = ['renderWhitespace', 'rulers'].map(name => config.inspect(name).defaultValue);
    const commands = (await v.commands.getCommands(true)).filter(id =>
      id.startsWith('editor.action.renderWhitespace.') || id === 'editor.action.toggleRenderWhitespace').sort();
    await v.window.showInformationMessage(JSON.stringify({ defaults, commands }));
    const results = await Promise.all(commands.map(async id => {
      try { return (await v.commands.executeCommand(id)) === undefined; }
      catch (error) { return error.message; }
    }));
    await v.window.showInformationMessage(JSON.stringify(results));
  });
  const commands = [
    'editor.action.renderWhitespace.all', 'editor.action.renderWhitespace.boundary', 'editor.action.renderWhitespace.none',
    'editor.action.renderWhitespace.selection', 'editor.action.renderWhitespace.trailing', 'editor.action.toggleRenderWhitespace',
  ];
  assert.deepEqual(await h.message(), { defaults: ['selection', []], commands });
  const requests = new Map();
  for (const _ of commands) {
    const request = await h.next('renderWhitespace');
    requests.set(request.id, request);
  }
  assert.deepEqual([...requests.keys()].sort(), commands);
  assert.equal(new Set([...requests.values()].map(request => request.requestId)).size, commands.length);
  h.result(requests.get(commands[5]), 'Settings are read-only', false);
  h.result(requests.get(commands[4]), null, false);
  for (const id of commands.slice(0, 4)) h.result(requests.get(id), null);
  assert.deepEqual(await h.message(), [true, true, true, true, 'Could not update editor.renderWhitespace.', 'Settings are read-only']);
  await h.stop();
});

test('editor settings honor resource and language scopes in a multi-root workspace', async t => {
  const p = project(t);
  const second = join(p.dir, 'other');
  const file = join(p.dir, 'Team.code-workspace');
  const folders = [{ name: 'Root', path: p.root }, { name: 'Other', path: second }];
  const workspace = { folders, settings: { 'editor.fontSize': 14, 'editor.lineHeight': 20, 'editor.lineNumbers': 'off' } };
  mkdirSync(second);
  writeFileSync(file, JSON.stringify(workspace));
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(folders), CODE_GPUI_WORKSPACE_FILE: file };
  const h = await run(t, p, async () => {
    const [root, other] = v.workspace.workspaceFolders;
    const uri = v.Uri.joinPath(other.uri, 'app.js');
    const language = { uri, languageId: 'javascript' };
    const config = scope => v.workspace.getConfiguration('editor', scope);
    await config(uri).update('fontSize', 16);
    await config(uri).update('rulers', [80, { column: 100, color: '#888888' }]);
    await config(uri).update('wordSeparators', '._');
    await config(language).update('lineHeight', 1.5, undefined, true);
    await config(language).update('lineNumbers', 'relative', undefined, true);
    await config(language).update('renderWhitespace', 'trailing', undefined, true);
    await config(language).update('wordSeparators', '', undefined, true);
    const read = scope => ['fontSize', 'lineHeight', 'lineNumbers', 'rulers', 'renderWhitespace', 'wordSeparators']
      .map(name => config(scope).get(name));
    await v.window.showInformationMessage(JSON.stringify([read(root.uri), read(uri), read(language)]));
  });
  const rulers = [80, { column: 100, color: '#888888' }];
  assert.deepEqual(await h.message(), [
    [14, 20, 'off', [], 'selection', '`~!@#$%^&*()-=+[{]}\\|;:\'",.<>/?'],
    [16, 20, 'off', rulers, 'selection', '._'], [16, 1.5, 'relative', rulers, 'trailing', ''],
  ]);
  assert.deepEqual(JSON.parse(readFileSync(file, 'utf8')), workspace);
  assert.deepEqual(JSON.parse(readFileSync(join(second, '.vscode', 'settings.json'), 'utf8')), {
    'editor.fontSize': 16, 'editor.rulers': rulers, 'editor.wordSeparators': '._',
    '[javascript]': {
      'editor.lineHeight': 1.5, 'editor.lineNumbers': 'relative',
      'editor.renderWhitespace': 'trailing', 'editor.wordSeparators': '',
    },
  });
  await h.stop();
});

test('indentation guides agree across nested and dotted reads with folder and language overrides', async t => {
  const p = project(t);
  const other = join(p.dir, 'other');
  mkdirSync(other);
  const folders = [{ name: 'Root', path: p.root }, { name: 'Other', path: other }];
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(folders) };
  const h = await run(t, p, async () => {
    const [root, folder] = v.workspace.workspaceFolders;
    const uri = v.Uri.joinPath(folder.uri, 'app.js');
    const js = { uri, languageId: 'javascript' };
    const guides = scope => v.workspace.getConfiguration('editor.guides', scope);
    const editor = scope => v.workspace.getConfiguration('editor', scope);
    const keys = ['indentation', 'highlightActiveIndentation'];
    const defaults = keys.map(key => guides().inspect(key).defaultValue);
    await guides(uri).update('indentation', false);
    await editor(uri).update('guides.highlightActiveIndentation', false);
    await guides(js).update('indentation', true, undefined, true);
    await guides(js).update('highlightActiveIndentation', 'always', undefined, true);
    const read = scope => ({
      section: keys.map(key => guides(scope).get(key)),
      dotted: keys.map(key => editor(scope).get('guides.' + key)),
      nested: keys.map(key => editor(scope).get('guides')[key]),
    });
    await v.window.showInformationMessage(JSON.stringify([defaults, read(root.uri), read(uri), read(js)]));
  });
  const values = pair => ({ section: pair, dotted: pair, nested: pair });
  assert.deepEqual(await h.message(), [[true, true], values([true, true]), values([false, false]), values([true, 'always'])]);
  assert.deepEqual(JSON.parse(readFileSync(join(other, '.vscode', 'settings.json'), 'utf8')), {
    'editor.guides.indentation': false, 'editor.guides.highlightActiveIndentation': false,
    '[javascript]': { 'editor.guides.indentation': true, 'editor.guides.highlightActiveIndentation': 'always' },
  });
  await h.stop();
});

test('native line-number modes round-trip through editor options without resetting indentation', async t => {
  const p = project(t);
  const h = await run(t, p, context => {
    const events = [];
    const styles = v.TextEditorLineNumbersStyle;
    const read = options => [styles[options.lineNumbers], options.tabSize, options.indentSize, options.insertSpaces];
    context.subscriptions.push(
      v.window.onDidChangeTextEditorOptions(event => events.push(read(event.options))),
      v.commands.registerCommand('test.numbers', (name, tabSize) => {
        const editor = v.window.activeTextEditor;
        if (tabSize) editor.options = { lineNumbers: styles[name], tabSize };
        else if (name) editor.options.lineNumbers = styles[name];
        return v.window.showInformationMessage(JSON.stringify({ current: read(editor.options), events: events.splice(0) }));
      }),
    );
    return v.window.showInformationMessage('"ready"');
  });
  assert.equal(await h.message(), 'ready');
  const ask = (...args) => h.send({ type: 'command', id: 'test.numbers', args });
  const path = p.path;
  const doc = { type: 'document', path, version: 1, active: true, text: 'a', languageId: 'plaintext', dirty: false };
  const options = { type: 'editorOptions', path, version: 1 };
  const indentation = { tabSize: 6, indentSize: 3, insertSpaces: false };
  h.send({ ...doc, lineNumbers: 3 });
  ask();
  assert.deepEqual(await h.message(), { current: ['Interval', 4, 4, true], events: [] });
  h.send({ ...options, indentation });
  h.send({ ...options, lineNumbers: 0 });
  h.send({ ...options, lineNumbers: 0 });
  h.send({ ...options, lineNumbers: 1, version: 0 });
  h.send({ ...options, lineNumbers: 42 });
  ask();
  assert.deepEqual(await h.message(), {
    current: ['Off', 6, 3, false], events: [['Interval', 6, 3, false], ['Off', 6, 3, false]],
  });
  h.send({ ...doc, version: 2, lineNumbers: 2 });
  h.send({ ...doc, version: 3, text: 'ab' });
  ask();
  const relative = ['Relative', 6, 3, false];
  assert.deepEqual(await h.message(), { current: relative, events: [relative] });
  ask('On');
  assert.deepEqual(await h.next('editorOptions'), { ...options, version: 3, options: { lineNumbers: 1 } });
  assert.deepEqual(await h.message(), { current: ['On', 6, 3, false], events: [] });
  h.send({ ...options, version: 3, lineNumbers: 1 });
  ask('Interval', 5);
  assert.deepEqual(await h.next('editorOptions'), { ...options, version: 3, options: { lineNumbers: 3, tabSize: 5 } });
  assert.deepEqual(await h.message(), { current: ['Interval', 5, 3, false], events: [['On', 6, 3, false]] });
  h.send({ ...options, version: 3, lineNumbers: 3, indentation: { ...indentation, tabSize: 5 } });
  ask();
  const interval = ['Interval', 5, 3, false];
  assert.deepEqual(await h.message(), { current: interval, events: [interval] });
  await h.stop();
});

test('native cursor styles round-trip through editor options', async t => {
  const p = project(t);
  const h = await run(t, p, context => {
    const events = [];
    const styles = v.TextEditorCursorStyle;
    context.subscriptions.push(
      v.window.onDidChangeTextEditorOptions(event => events.push(styles[event.options.cursorStyle])),
      v.commands.registerCommand('test.cursor', name => {
        const editor = v.window.activeTextEditor;
        if (name) editor.options = { cursorStyle: styles[name] };
        return v.window.showInformationMessage(JSON.stringify([styles[editor.options.cursorStyle], events.splice(0)]));
      }),
    );
    return v.window.showInformationMessage('"ready"');
  });
  assert.equal(await h.message(), 'ready');
  const ask = async (...args) => {
    h.send({ type: 'command', id: 'test.cursor', args });
    return h.message();
  };
  const { path } = p;
  const doc = { type: 'document', path, version: 1, active: true, text: 'a', languageId: 'plaintext', dirty: false };
  const options = { type: 'editorOptions', path, version: 1 };
  h.send({ ...doc, cursorStyle: 5 });
  assert.deepEqual(await ask(), ['BlockOutline', []]);
  h.send({ ...options, cursorStyle: 6 });
  h.send({ ...options, cursorStyle: 9 });
  assert.deepEqual(await ask(), ['UnderlineThin', ['UnderlineThin']]);
  assert.deepEqual(await ask('Block'), ['Block', []]);
  assert.deepEqual(await h.next('editorOptions'), { ...options, options: { cursorStyle: 2 } });
  // A later snapshot keeps the style that native confirmed.
  h.send({ ...options, cursorStyle: 2 });
  h.send({ ...doc, version: 2, text: 'ab' });
  assert.deepEqual(await ask(), ['Block', ['Block']]);
  await h.stop();
});

test('per-file indentation stays in sync with VS Code, formatter options and native commands', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test/editor-options-fixture'));
  const initial = { tabSize: 2, insertSpaces: true, indentSize: null };
  const path = p.path;
  const doc = { type: 'document', path, version: 3, active: true, text: '  a', languageId: 'plaintext', dirty: true, indentation: initial };
  const ask = (...args) => h.send({ type: 'command', id: 'test.options', args });
  h.send(doc);
  ask();
  assert.deepEqual(await h.message(), { current: [2,2,true], events: [] });
  const update = { tabSize: 6, indentSize: 3, insertSpaces: false };
  ask(update);
  const request = await h.next('editorOptions');
  assert.deepEqual(request, { type: 'editorOptions', path, version: 3, options: update });
  await h.message();
  h.send({ type: 'editorOptions', path, version: 3, indentation: update });
  h.send({ type: 'editorOptions', path, version: 2, indentation: initial });
  h.send({ ...doc, indentation: update });
  ask();
  assert.deepEqual(await h.message(), { current: [6,3,false], events: [[path,6,3,false]] });
  h.send({ type: 'format', path, part: false });
  assert.deepEqual(await h.message(), [6,false]);
  ask(null, 'editor.action.indentationToSpaces');
  const convert = await h.next('indentation');
  assert.equal(convert.path, path);
  assert.equal(convert.command, 'editor.action.indentationToSpaces');
  h.send({ type: 'editorOptions', path, version: 3, indentation: initial });
  h.result(convert);
  assert.deepEqual(await h.message(), { current: [2,2,true], events: [[path,2,2,true]] });
  await h.stop();
});

test('extensions read the defaults of screencast mode', async t => {
  const h = await run(t, project(t), async () => {
    const settings = v.workspace.getConfiguration('screencastMode');
    const names = ['verticalOffset', 'fontSize', 'keyboardOverlayTimeout', 'mouseIndicatorColor', 'mouseIndicatorSize'];
    await v.window.showInformationMessage(JSON.stringify([...names.map(name => settings.inspect(name).defaultValue),
      settings.get('keyboardOptions')]));
  });
  assert.deepEqual(await h.message(), [20, 56, 800, '#FF0000', 20, { showKeys: true, showKeybindings: true,
    showCommands: true, showCommandGroups: false, showSingleEditorCursorMoves: true }]);
  await h.stop();
});

test('extensions see the settings for colors and can use the color picker', async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({
    'editor.colorDecoratorsActivatedOn': 'click',
    'editor.colorDecoratorsLimit': 20,
    '[css]': { 'editor.defaultColorDecorators': 'always' },
  }));
  const h = await run(t, p, async () => {
    const names = ['colorDecorators', 'colorDecoratorsActivatedOn', 'colorDecoratorsLimit', 'defaultColorDecorators'];
    const settings = v.workspace.getConfiguration('editor');
    const css = v.workspace.getConfiguration('editor', { languageId: 'css' });
    const id = 'editor.action.showOrFocusStandaloneColorPicker';
    const known = (await v.commands.getCommands(true)).filter(id => id.includes('ColorPicker')).sort();
    await v.window.showInformationMessage(JSON.stringify({
      defaults: names.map(name => settings.inspect(name).defaultValue),
      configured: names.map(name => settings.get(name)),
      css: css.get('defaultColorDecorators'), known,
    }));
    await v.commands.executeCommand(id);
  });
  assert.deepEqual(await h.message(), {
    defaults: [true, 'clickAndHover', 500, 'auto'],
    configured: [true, 'click', 20, 'auto'],
    css: 'always',
    known: ['editor.action.hideColorPicker', 'editor.action.insertColorWithStandaloneColorPicker',
      'editor.action.showOrFocusStandaloneColorPicker'],
  });
  const request = await h.next('nativeCommand');
  assert.equal(request.id, 'editor.action.showOrFocusStandaloneColorPicker');
  h.result(request);
  await h.stop();
});

test('split editors in a group have the settings and commands of VS Code', async t => {
  const expected = {
    'editor.splitInGroupLayout': 'horizontal', 'settings.useSplitJSON': false,
    'settings.openDefaultSettings': false, 'settings.openDefaultKeybindings': false,
  };
  const p = project(t);
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(Object.keys(expected)));
  const h = await run(t, p, async context => {
    const names = require(context.asAbsolutePath('names.json'));
    const config = v.workspace.getConfiguration('workbench');
    const defaults = Object.fromEntries(names.map(name => [name, config.inspect(name).defaultValue]));
    const ids = ['splitEditorInGroup', 'joinEditorInGroup', 'toggleSplitEditorInGroup', 'toggleSplitEditorInGroupLayout',
      'focusFirstSideEditor', 'focusSecondSideEditor', 'focusOtherSideEditor'].map(id => 'workbench.action.' + id);
    const commands = new Set(await v.commands.getCommands());
    await v.window.showInformationMessage(JSON.stringify({ defaults, missing: ids.filter(id => !commands.has(id)) }));
    await v.commands.executeCommand('workbench.action.splitEditorInGroup');
  });
  assert.deepEqual(await h.message(), { defaults: expected, missing: [] });
  const request = await h.next('nativeCommand');
  assert.equal(request.id, 'workbench.action.splitEditorInGroup');
  h.result(request);
  await h.stop();
});
