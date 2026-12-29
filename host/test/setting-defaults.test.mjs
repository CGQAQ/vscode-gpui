import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const manifest = (name, contributes, main) => ({ name, displayName: name === 'first' ? undefined : 'The Second', publisher: 'test', version: '1.0.0',
  engines: { vscode: '*' }, contributes, capabilities: { untrustedWorkspaces: { supported: 'limited', restrictedConfigurations: [name + '.path'] } }, ...main });

test('extensions give settings other defaults, in general and for languages', async t => {
  const p = project(t);
  const install = (name, contributes, code) => {
    const root = join(p.root, name);
    mkdirSync(root);
    const main = code && { main: './extension.cjs', activationEvents: ['onCommand:test.read'] };
    writeFileSync(join(root, 'package.json'), JSON.stringify(manifest(name, contributes, main)));
    if (code) writeFileSync(join(root, 'extension.cjs'), code);
    return root;
  };
  const first = install('first', {
    configuration: { properties: {
      'first.size': { type: 'number', default: 1 }, 'first.map': { type: 'object', default: { a: 1, b: 1 } },
      'first.path': { type: 'string', default: '', scope: 'machine' }, 'first.kept': { type: 'number', default: 1 },
    } },
    configurationDefaults: { '[json]': { 'editor.quickSuggestions': { strings: true }, 'editor.tabSize': 2 } },
  });
  const second = install('second', {
    configurationDefaults: {
      'first.size': 5, 'first.map': { b: 2 }, 'first.path': 'C:/run.exe', 'first.kept': 2, 'http.proxy': 'http://example.com',
      '[json]': { 'editor.quickSuggestions': { comments: true }, 'first.path': 'C:/run.exe' },
      '[json][jsonc]': { 'first.size': 6 },
    },
  }, `
    const { commands, window, workspace } = require('vscode');
    exports.activate = () => commands.registerCommand('test.read', () => {
      const value = (key, languageId) => workspace.getConfiguration(undefined, { languageId }).get(key);
      const inspected = workspace.getConfiguration().inspect('first.size');
      window.showInformationMessage(JSON.stringify([
        value('first.size', 'rust'), value('first.size', 'json'), value('first.map', 'rust'), value('first.path', 'json'),
        value('first.kept', 'rust'), value('editor.tabSize', 'json'), value('editor.tabSize', 'rust'),
        value('http.proxy', 'rust') || '', value('editor.quickSuggestions', 'json').strings, inspected.defaultValue,
      ]));
    });
  `);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), '{ "first.kept": 3 }');
  const h = await launch(t, p, first, second);
  assert.deepEqual(h.ready.settingDefaults, {
    '[git-commit]': { 'editor.rulers': [50, 72], 'editor.wordWrap': 'off', 'workbench.editor.restoreViewState': false },
    '[json]': { 'editor.quickSuggestions': { strings: true, comments: true }, 'editor.tabSize': 2, 'editor.suggest.insertMode': 'replace' },
    '[json][jsonc]': { 'first.size': 6 },
    'first.size': 5, 'first.map': { a: 1, b: 2 }, 'first.kept': 2,
  });
  // The page says who changed a default.
  assert.deepEqual(h.ready.defaultSources, {
    '[git-commit]': { 'editor.rulers': ['Git'], 'editor.wordWrap': ['Git'] },
    '[json]': { 'editor.quickSuggestions': ['first', 'The Second'], 'editor.tabSize': ['first'] },
    '[json][jsonc]': { 'first.size': ['The Second'] },
    'first.size': ['The Second'], 'first.map': ['The Second'], 'first.kept': ['The Second'],
  });
  const row = key => h.ready.preferences.find(item => item.key === key);
  assert.equal(row('first.size').default, 5);
  assert.deepEqual(row('first.path').tags, ['requireTrustedWorkspace']);
  assert.deepEqual(row('first.size').tags, []);
  h.command('test.read');
  assert.deepEqual(await h.message(), [5, 6, { a: 1, b: 2 }, '', 3, 2, 4, '', true, 5]);
  await h.stop();
});
