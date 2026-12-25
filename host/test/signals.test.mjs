import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const auto = ['positionHasError', 'positionHasWarning', 'lineHasError', 'lineHasWarning', 'lineHasFoldedArea', 'lineHasBreakpoint',
  'terminalQuickFix', 'onDebugBreak', 'taskCompleted', 'taskFailed', 'terminalCommandFailed', 'terminalCommandSucceeded',
  'terminalBell', 'notebookCellCompleted', 'notebookCellFailed', 'clear', 'noInlayHints', 'nextEditSuggestion'];
const silent = ['lineHasInlineSuggestion', 'diffLineInserted', 'diffLineDeleted', 'diffLineModified', 'codeActionTriggered',
  'codeActionApplied'];

test('signals and their options have the defaults of VS Code and native commands', async t => {
  const all = (names, value) => names.map(name => ['accessibility.signals.' + name, value]);
  // VS Code only has defaults for the numbers in it, so the object is empty.
  const delays = name => ['accessibility.signalOptions.experimental.delays.' + name, {}];
  const expected = Object.fromEntries([
    ...all(auto, { sound: 'auto', announcement: 'auto' }), ...all(silent, { sound: 'auto' }),
    ...all(['progress'], { sound: 'auto', announcement: 'off' }),
    ...all(['save', 'format'], { sound: 'never', announcement: 'never' }),
    ['accessibility.signalOptions.volume', 70], ['accessibility.signalOptions.debouncePositionChanges', false],
    delays('general'), delays('errorAtPosition'), delays('warningAtPosition'),
    ['editor.accessibilitySupport', 'auto'],
  ]);
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify({
    'accessibility.signals.lineHasError': { sound: 'on' },
  }));
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(Object.keys(expected)));
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'signals', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  const ids = ['accessibility.announcement.help', 'editor.action.toggleScreenReaderAccessibilityMode', 'signals.sounds.help'];
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { commands, window, workspace } = require('vscode');
    exports.activate = async () => {
      const config = workspace.getConfiguration();
      const defaults = Object.fromEntries(require('./names.json').map(name => [name, config.inspect(name).defaultValue]));
      const ids = ${JSON.stringify(ids)};
      const known = (await commands.getCommands(true)).filter(id => ids.includes(id)).sort();
      const own = config.get('accessibility.signals.lineHasError').sound;
      await window.showInformationMessage(JSON.stringify({ defaults, known, own }));
      await commands.executeCommand(ids[2]);
      await window.showInformationMessage('"listed"');
    };`);
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), { defaults: expected, known: ids, own: 'on' });
  const request = await h.next('nativeCommand');
  assert.equal(request.id, ids[2]);
  h.result(request, null);
  assert.equal(await h.message(), 'listed');
  await h.stop();
});

test('formatting tells whether the user asked for it', async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify({ 'editor.formatOnSave': true }));
  const h = await launch(t, p, resolve('test/formatting-fixture'));
  const doc = {
    type: 'document', path: resolve(p.root, 'formatting.js'), version: 1, languageId: 'javascript',
    explicitLanguage: true, text: 'let x=1;\n', active: true, dirty: true,
    anchor: { line: 0, character: 0 }, activePosition: { line: 0, character: 0 },
  };
  const edited = async () => {
    const edit = await h.next('edit');
    h.send({ ...doc, text: edit.text, version: ++doc.version });
    h.result(edit);
  };
  h.send(doc);
  h.send({ type: 'format', path: doc.path });
  await edited();
  assert.deepEqual(await h.next('signal'), { type: 'signal', name: 'format', asked: true });
  h.send({ ...doc, version: ++doc.version });
  h.send({ type: 'prepareSave', reason: 'manual', session: 3, path: doc.path, version: doc.version });
  await edited();
  assert.deepEqual(await h.next('signal'), { type: 'signal', name: 'format', asked: false });
  await h.next('preparedSave');
  await h.stop();
});

test('a code action tells when it starts and when it is done', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test/hovers-fixture'));
  h.send({ type: 'document', languageId: 'plaintext', path: p.path, version: 1, text: 'mix fix all none\n', active: true, dirty: true });
  const run = (command, character) => h.send({
    type: 'language', feature: 'codeAction', command, path: p.path, version: 1, position: { line: 0, character },
  });
  // Without any action there is nothing to tell.
  run('editor.action.autoFix', 13);
  assert.equal((await h.next('message')).text, 'No auto fixes available');
  assert.ok(!h.pendingTypes().includes('signal'));
  run('editor.action.autoFix', 4);
  assert.equal((await h.next('signal')).name, 'codeActionTriggered');
  assert.equal(await h.message(), 'Best fix');
  assert.equal((await h.next('signal')).name, 'codeActionApplied');
  await h.stop();
});
