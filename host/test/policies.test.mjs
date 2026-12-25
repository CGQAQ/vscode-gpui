import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { folder, policies, templates } from '../../scripts/policy-templates.mjs';
import { launch, project } from './helpers.mjs';

test('the policies are those of VS Code, except for what this editor doesn\'t have', () => {
  const file = join(import.meta.dirname, '..', 'dist', 'schemas', 'policies.json');
  const all = JSON.parse(readFileSync(file, 'utf8'));
  for (const { name, setting, category, type, choices, minimum, description, example } of policies) {
    const known = all.find(known => known.name === name);
    assert.ok(known, name);
    assert.deepEqual([known.setting, known.category, [known.type].flat()[0], known.minimum], [setting, category, type, minimum], name);
    assert.deepEqual(choices?.map(([value]) => value), known.choices, name);
    assert.ok(description && (choices ? choices.some(([value]) => value === example) : typeof example === type), name);
  }
  // Whoever adds one of these to the list needs the setting behind it first.
  const others = all.filter(({ name }) => !policies.some(policy => policy.name === name));
  const absent = others.filter(({ category }) => ['Extensions', 'Update'].includes(category)).map(({ name }) => name);
  assert.deepEqual(absent, ['ExtensionGalleryAuthProvider', 'ExtensionGalleryServiceUrl', 'UpdateRestartWhenIdle']);
  assert.deepEqual([...new Set(others.map(({ category }) => category))].sort(), ['Extensions', 'IntegratedTerminal', 'InteractiveSession', 'Update']);
});

test('the templates for administrators fit the list. If not, run node scripts/policy-templates.mjs', () => {
  const all = templates();
  for (const [name, text] of Object.entries(all)) {
    assert.equal(readFileSync(join(folder, name), 'utf8').replaceAll('\r\n', '\n'), text, name);
  }
  // Windows shows nothing if one of these is missing.
  const names = (text, pattern) => [...new Set(Array.from(text.matchAll(pattern), ([, name]) => name))].sort();
  const words = all['en-US/CodeGPUI.adml'];
  for (const kind of ['string', 'presentation']) {
    assert.deepEqual(names(all['CodeGPUI.admx'], new RegExp(`\\$\\(${kind}\\.(\\w+)\\)`, 'g')), names(words, new RegExp(`<${kind} id="(\\w+)"`, 'g')));
  }
});

test('a policy wins over all settings of extensions, and nobody can write it', async t => {
  const p = project(t);
  const settings = join(p.root, '.vscode', 'settings.json');
  mkdirSync(join(p.root, '.vscode'));
  mkdirSync(join(p.dir, 'state'));
  const text = '{"extensions.allowed": {"mine": true}, "update.mode": "start"}';
  writeFileSync(join(p.dir, 'state', 'settings.json'), text);
  writeFileSync(settings, '{"extensions.allowed": {"theirs": true}}');
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'local', name: 'policies', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: 'test.cjs',
    contributes: {
      commands: ['look', 'write', 'none'].map(name => ({ command: 'demo.' + name, title: name })),
      menus: { commandPalette: [{ command: 'demo.none', when: 'config.update.mode == none' }] },
    },
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { commands, window, workspace } = require('vscode');
    exports.activate = context => {
      const tell = value => window.showInformationMessage(JSON.stringify(value));
      const events = [];
      workspace.onDidChangeConfiguration(event =>
        events.push(['update.mode', 'extensions.allowed', 'extensions.autoUpdate'].filter(key => event.affectsConfiguration(key))));
      commands.registerCommand('demo.none', () => {});
      commands.registerCommand('demo.look', () => {
        const config = workspace.getConfiguration();
        const { defaultValue, globalValue } = config.inspect('update.mode');
        const inspected = [defaultValue, globalValue];
        return tell([config.get('update.mode'), config.get('extensions.allowed'), inspected, events.splice(0)]);
      });
      commands.registerCommand('demo.write', async () => {
        const said = [];
        for (const target of [true, false]) {
          try { await workspace.getConfiguration('update').update('mode', 'none', target); said.push('written'); }
          catch (error) { said.push(error.message); }
        }
        return tell(said);
      });
    };
  `);
  p.env = { CODE_GPUI_POLICIES: JSON.stringify({ 'update.mode': 'none', 'extensions.allowed': { local: true } }) };
  const h = await launch(t, p, p.dir);
  const ask = async name => { h.command('demo.' + name); return h.message(); };
  // An extension sees a policy where a default is, as in VS Code.
  assert.deepEqual(await ask('look'), ['none', { local: true }, ['none', 'start'], []]);
  const refused = 'Unable to write update.mode because it is configured in system policy.';
  assert.deepEqual(await ask('write'), [refused, refused]);
  assert.equal(readFileSync(join(p.dir, 'state', 'settings.json'), 'utf8'), text);
  h.send({ type: 'policies', values: { 'extensions.allowed': { local: true } } });
  assert.deepEqual(await ask('look'), ['start', { local: true }, ['manual', 'start'], [['update.mode']]]);
  assert.equal((await ask('write'))[0], 'written');
  h.send({ type: 'policies', values: { 'update.mode': 'default' } });
  const [mode, allowed] = await ask('look');
  assert.deepEqual([mode, allowed], ['default', { mine: true }]);
  await h.stop();
});
