import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

test('terminal settings have the defaults of VS Code', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'terminal-options', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  const right = { darwin: 'selectWord', win32: 'copyPaste' }[process.platform] ?? 'default';
  const expected = {
    copyOnSelection: false, rightClickBehavior: right, middleClickBehavior: 'default', altClickMovesCursor: true,
    wordSeparators: ' ()[]{}\',"`─‘’“”|', enableMultiLinePasteWarning: 'auto', ignoreBracketedPasteMode: false,
    commandsToSkipShell: [], sendKeybindingsToShell: false, allowChords: true, macOptionIsMeta: false,
    macOptionClickForcesSelection: false, letterSpacing: 0, minimumContrastRatio: 4.5, cursorStyle: 'block',
    cursorStyleInactive: 'outline', cursorWidth: 1, cursorBlinking: false, scrollback: 1000, enableVisualBell: false,
    enableBell: false, enableNotifications: true, showLinkHover: true, inheritEnv: true,
    'shellIntegration.timeout': -1, 'shellIntegration.history': 100, 'shellIntegration.environmentReporting': false, 'tabs.enableAnimation': true,
    bellDuration: 1000, cwd: '', splitCwd: 'inherited', defaultLocation: 'view', confirmOnKill: 'editor',
    confirmOnExit: 'never', ignoreProcessNames: ['starship', 'oh-my-posh', 'bash', 'zsh'], showExitAlert: true,
    hideOnStartup: 'never', enablePersistentSessions: true, persistentSessionReviveProcess: 'onExit',
    persistentSessionScrollback: 100, hideOnLastClosed: true, 'tabs.enabled': true, 'tabs.hideCondition': 'singleTerminal',
    'tabs.showActiveTerminal': 'singleTerminalOrNarrow', 'tabs.showActions': 'singleTerminalOrNarrow', 'tabs.location': 'right',
    'tabs.focusMode': 'doubleClick', 'tabs.separator': ' - ', 'tabs.title': '${process}',
    'tabs.description': '${task}${separator}${local}${separator}${host}${separator}${cwdFolder}',
    'tabs.defaultIcon': 'terminal', 'tabs.defaultColor': null, 'shellIntegration.enabled': true,
    'suggest.enabled': true, 'suggest.quickSuggestions': { commands: 'off', arguments: 'off', unknown: 'off' },
    'suggest.suggestOnTriggerCharacters': false, 'suggest.runOnEnter': 'never', 'suggest.selectionMode': 'partial',
    'suggest.showStatusBar': true, 'suggest.cdPath': 'absolute', 'suggest.inlineSuggestion': 'alwaysOnTop',
    'suggest.upArrowNavigatesHistory': true, 'suggest.insertTrailingSpace': false,
    'shellIntegration.decorationsEnabled': 'both', 'shellIntegration.showCommandGuide': true,
    'shellIntegration.quickFixEnabled': true, 'stickyScroll.enabled': true, 'stickyScroll.maxLineCount': 5,
    'stickyScroll.ignoredCommands': ['clear', 'cls', 'clear-host', 'agent', 'agy', 'copilot', 'claude', 'codex', 'gemini'],
    'resizeDimensionsOverlay.enabled': true, focusAfterRun: 'none', tabStopWidth: 8,
    customGlyphs: true, rescaleOverlappingGlyphs: true, enableFileLinks: 'on',
    enableImages: false, enableKittyKeyboardProtocol: true, enableWin32InputMode: false,
    environmentChangesRelaunch: true, autoReplies: {}, detectLocale: 'auto', useWslProfiles: true, allowInUntrustedWorkspace: false,
    ['automationProfile.' + ({ win32: 'windows', darwin: 'osx' }[process.platform] ?? 'linux')]: null,
    allowedLinkSchemes: ['file', 'http', 'https', 'mailto', 'vscode', 'vscode-insiders'],
  };
  writeFileSync(join(p.dir, 'test.cjs'), `const v = require('vscode');
exports.activate = () => {
  const settings = v.workspace.getConfiguration('terminal.integrated');
  const values = ${JSON.stringify(Object.keys(expected))}.map(name => [name, settings.inspect(name).defaultValue]);
  v.window.showInformationMessage(JSON.stringify(Object.fromEntries(values)));
};`);
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), expected);
  await h.stop();
});

test('a terminal without a place opens where the settings say', async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({ 'terminal.integrated.defaultLocation': 'editor' }));
  const h = await launch(t, p, resolve('test/editor-terminal-fixture'));
  for (const [mode, editor] of [['none', { preserveFocus: false }], ['panel', undefined]]) {
    h.send({ type: 'command', id: 'editorPty.open', args: [mode] });
    const { event } = await h.next('terminal');
    assert.equal(event.op, 'open');
    assert.deepEqual(event.editor, editor);
    assert.equal((await h.next('terminal')).event.op, 'data');
  }
  await h.stop();
});

test('a terminal of an extension keeps its icon and its color', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'terminal-faces', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `const { EventEmitter, ThemeColor, ThemeIcon, window } = require('vscode');
exports.activate = () => {
  const pty = () => ({ onDidWrite: new EventEmitter().event, open() {}, close() {} });
  window.createTerminal({ pty: pty(), iconPath: new ThemeIcon('rocket', new ThemeColor('terminal.ansiRed')) });
  window.createTerminal({ name: 'Server', pty: pty(), iconPath: new ThemeIcon('server'), color: new ThemeColor('terminal.ansiBlue') });
  window.createTerminal({ name: 'Plain', pty: pty() });
};`);
  const h = await launch(t, p, p.dir);
  const faces = [];
  while (faces.length < 3) {
    const { event } = await h.next('terminal');
    if (event.op === 'open') faces.push([event.name, event.unnamed, event.icon, event.color]);
  }
  assert.deepEqual(faces, [
    ['Terminal', true, 'rocket', 'terminal.ansiRed'],
    ['Server', undefined, 'server', 'terminal.ansiBlue'],
    ['Plain', undefined, undefined, undefined],
  ]);
  await h.stop();
});
