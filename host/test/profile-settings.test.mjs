import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const read = path => JSON.parse(readFileSync(path, 'utf8'));

test('a profile has its own settings beside those of the application', async t => {
  const p = project(t);
  const state = join(p.dir, 'state');
  const own = join(state, 'profiles', 'ab12', 'settings.json');
  const shared = join(state, 'settings.json');
  mkdirSync(join(own, '..'), { recursive: true });
  writeFileSync(own, JSON.stringify({
    'editor.fontSize': 20, 'editor.tabSize': 8, 'demo.everywhere': 'own', 'window.closeWhenEmpty': true,
    '[rust]': { 'editor.fontSize': 9, 'editor.tabSize': 2 },
  }));
  writeFileSync(shared, JSON.stringify({
    'workbench.settings.applyToAllProfiles': ['editor.tabSize'], 'editor.fontSize': 12, 'editor.tabSize': 3,
    'demo.everywhere': 'shared', 'demo.value': 1, '[rust]': { 'editor.tabSize': 5 },
  }));
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'profile', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' }, main: 'test.cjs',
    contributes: {
      commands: [{ command: 'demo.look', title: 'Look' }, { command: 'demo.write', title: 'Write' }],
      configuration: { properties: {
        'demo.value': { type: 'number', default: 0 },
        'demo.everywhere': { type: 'string', default: '', scope: 'application' },
      } },
    },
  }));
  const activate = context => {
    const look = () => {
      const get = (key, scope) => v.workspace.getConfiguration(undefined, scope).get(key);
      const rust = { languageId: 'rust' };
      return v.window.showInformationMessage(JSON.stringify([get('editor.fontSize'), get('editor.tabSize'),
        get('demo.everywhere'), get('demo.value'), get('editor.fontSize', rust), get('editor.tabSize', rust),
        get('window.newWindowProfile'), get('workbench.settings.applyToAllProfiles')]));
    };
    context.subscriptions.push(v.commands.registerCommand('demo.look', look),
      v.workspace.onDidChangeConfiguration(e => { if (e.affectsConfiguration('demo.value')) look(); }),
      v.commands.registerCommand('demo.write', async () => {
        const config = v.workspace.getConfiguration();
        await config.update('demo.everywhere', 'written', true);
        await config.update('editor.tabSize', 4, true);
        await config.update('editor.fontSize', 21, true);
        await look();
      }));
  };
  writeFileSync(join(p.dir, 'test.cjs'), "const v = require('vscode'); exports.activate = " + activate.toString());
  const keys = join(own, '..', 'keybindings.json');
  const h = await launch(t, { ...p, env: { CODE_GPUI_USER_SETTINGS: own, CODE_GPUI_USER_KEYBINDINGS: keys } }, p.dir);
  h.command('demo.look');
  assert.deepEqual(await h.message(), [20, 3, 'shared', 0, 9, 5, null, ['editor.tabSize']]);

  // A change goes to the file that decides about the setting.
  h.command('demo.write');
  assert.deepEqual((await h.message()).slice(0, 4), [21, 4, 'written', 0]);
  assert.equal(read(own)['editor.fontSize'], 21);
  assert.equal(read(own)['editor.tabSize'], 8);
  assert.equal(read(own)['demo.everywhere'], 'own');
  assert.equal(read(shared)['demo.everywhere'], 'written');
  assert.equal(read(shared)['editor.tabSize'], 4);
  assert.equal(read(shared)['editor.fontSize'], 12);

  // Both files are followed.
  writeFileSync(own, JSON.stringify({ ...read(own), 'demo.value': 7 }));
  assert.equal((await h.message())[3], 7);
  writeFileSync(shared, JSON.stringify({
    ...read(shared), 'workbench.settings.applyToAllProfiles': ['demo.value'], 'demo.value': 2,
  }));
  assert.deepEqual((await h.message()).slice(0, 4), [21, 8, 'written', 2]);
  await h.stop();

  // A mistake in one file leaves the others alone.
  writeFileSync(own, '{"editor.fontSize": 30,, "demo.value": ');
  const errors = [];
  const handle = event => event.level === 'error' && errors.push(event.text);
  const next = await launch(t, { ...p, handle, env: { CODE_GPUI_USER_SETTINGS: own, CODE_GPUI_USER_KEYBINDINGS: keys } }, p.dir);
  next.command('demo.look');
  assert.deepEqual((await next.message()).slice(0, 4), [30, 4, 'written', 2]);
  assert.deepEqual(errors, ['Invalid JSONC object in ' + own]);
  await next.stop(/Error: Invalid JSONC object/);
});
