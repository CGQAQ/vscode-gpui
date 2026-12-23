import assert from 'node:assert/strict';
import { join, resolve } from 'node:path';
import { mkdirSync, symlinkSync, writeFileSync } from 'node:fs';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

test('loads a theme-only extension, resolves includes and broadcasts changes through Code - OSS', async t => {
  const projectRoot = project(t);
  const paper = resolve('../examples/paper-theme');
  const host = await launch(t, projectRoot, paper, resolve('test/theme-fixture'));
  const { items } = await host.next('themes');
  assert.equal(items.length, 1);
  const theme = items[0];
  assert.equal(theme.kind, 'light');
  assert.equal(theme.colors['editor.background'], '#fffaf0');
  assert.equal(theme.colors['terminal.ansiBlue'], '#145286');
  assert.equal(theme.colors['terminal.selectionBackground'], '#26756755');
  assert.equal(theme.tokens.keyword, '#863466');
  assert.equal(theme.tokens.function, '#365483');
  host.command('test.theme');
  assert.equal((await host.next('message')).text, 'Theme kind 2');
  host.send({ type: 'colorTheme', id: theme.id, kind: theme.kind, persist: true });
  assert.equal((await host.next('message')).text, 'Theme kind 1');
  assert.equal((await host.next('message')).text, theme.id);
  host.send({ type: 'colorTheme', id: 'Default Dark Modern', kind: 'dark' });
  assert.equal((await host.next('message')).text, 'Theme kind 2');
  host.command('workbench.action.selectTheme');
  await host.next('selectTheme');
  await host.stop();
  const restarted = await launch(t, projectRoot, paper, resolve('test/theme-fixture'));
  assert.equal((await restarted.next('themes')).selected, theme.id);
  restarted.command('test.theme');
  assert.equal((await restarted.next('message')).text, 'Theme kind 1');
  writeFileSync(join(projectRoot.dir, 'state', 'settings.json'), '{}');
  assert.equal((await restarted.next('themes')).selected, 'Default Dark Modern');
  await restarted.stop();
});

test('reads JSONC, short colors and tmTheme tokens, rejects escaping and cyclic includes', async t => {
  const p = project(t);
  writeFileSync(join(p.root, 'package.json'), JSON.stringify({
    publisher: 'gpui', name: 'test-theme', version: '1.0.0', engines: { vscode: '^1.90.0' },
    contributes: { themes: ['ok', 'cycle', 'outside'].map(id => ({ id, uiTheme: 'hc-black', path: id + '.json' })) },
  }));
  writeFileSync(join(p.root, 'cycle.json'), '{"include":"cycle.json"}');
  mkdirSync(join(p.dir, 'external'));
  writeFileSync(join(p.dir, 'external/theme.json'), '{"colors":{"foreground":"#eee"}}');
  symlinkSync(join(p.dir, 'external'), join(p.root, 'linked'), 'junction');
  writeFileSync(join(p.root, 'outside.json'), '{"include":"linked/theme.json"}');
  writeFileSync(join(p.root, 'ok.json'), '{/* JSONC */ "colors":{"editor.background":"#123",}, "tokenColors":"tokens.tmTheme"}');
  writeFileSync(join(p.root, 'tokens.tmTheme'), '<plist><dict><key>settings</key><array><dict><key>scope</key><string>keyword</string><key>settings</key><dict><key>foreground</key><string>#f00</string></dict></dict></array></dict></plist>');
  const host = await launch(t, p, p.root);
  const { items } = await host.next('themes');
  assert.equal(items.length, 1);
  assert.equal(items[0].kind, 'hcDark');
  assert.equal(items[0].colors['editor.background'], '#112233');
  assert.equal(items[0].tokens.keyword, '#ff0000');
  await host.stop();
});

test('product icon command and configuration are visible to extensions', async t => {
  const projectRoot = project(t);
  for (const value of ['Default', 'sample-icons']) {
    if (value !== 'Default') {
      writeFileSync(join(projectRoot.dir, 'state', 'settings.json'), JSON.stringify({ 'workbench.productIconTheme': value }));
    }
    const host = await launch(t, projectRoot, resolve('test/theme-fixture'));
    host.command('test.theme');
    await host.next('message');
    host.command('test.productIcons');
    assert.deepEqual(JSON.parse((await host.next('message')).text), { value, available: true });
    host.command('workbench.action.selectProductIconTheme');
    await host.next('selectProductIconTheme');
    await host.stop();
  }
});

const parsed = text => JSON.parse(text.replace(/^\s*\/\/.*$/gm, '').replace(/,(\s*[}\]])/g, '$1'));

test('the colors of now become a theme file with the defaults commented out', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('../examples/paper-theme'));
  const [theme] = (await h.next('themes')).items;
  h.send({ type: 'colorTheme', id: theme.id, kind: theme.kind });
  h.send({ type: 'generateColorTheme', kind: theme.kind, colors: { ...theme.colors, 'demo.own': '#abc' }, tokens: { keyword: '#010203' } });
  const doc = await h.next('virtualDocument');
  assert.equal(doc.languageId, 'jsonc');
  assert.equal(doc.preview, false);
  h.result(doc);
  const data = parsed(doc.text);
  assert.deepEqual(Object.keys(data), ['$schema', 'type', 'colors', 'tokenColors']);
  assert.equal(data.$schema, 'vscode://schemas/color-theme');
  assert.equal(data.type, 'light');
  assert.equal(data.colors['editor.background'], '#fffaf0');
  assert.equal(data.colors['terminal.selectionBackground'], '#26756755');
  assert.equal(data.colors['demo.own'], '#aabbcc');
  assert.ok(data.tokenColors.length && !data.tokenColors.some(rule => rule.settings.foreground === '#010203'));
  assert.deepEqual(Object.keys(data.colors), Object.keys(data.colors).toSorted());
  assert.match(doc.text, /^\t\t\/\/"badge\.background": "#c4c4c4",$/m);
  assert.match(doc.text, /^\t\t\/\/"contrastBorder": null,?$/m);

  // A built-in theme has no rules. Its few colors stand for them.
  h.send({ type: 'colorTheme', id: 'Default Dark Modern', kind: 'dark' });
  h.send({ type: 'generateColorTheme', kind: 'dark', colors: { 'editor.background': '#1f1f1f' }, tokens: { keyword: '#010203' } });
  const plain = await h.next('virtualDocument');
  h.result(plain);
  assert.deepEqual(parsed(plain.text).tokenColors, [{ scope: ['keyword', 'storage'], settings: { foreground: '#010203' } }]);
  await h.stop();
});

test('a theme file is previewed with its text, its includes and the kind that it asks for', async t => {
  const p = project(t);
  const themes = join(p.root, 'themes');
  mkdirSync(themes);
  const path = join(themes, 'mine-color-theme.json');
  writeFileSync(path, 'old');
  const h = await launch(t, p, resolve('../examples/paper-theme'));
  await h.next('themes');
  const preview = async (text, extra) => {
    h.send({ type: 'previewThemeFile', path, name: 'mine-color-theme.json', text, ...extra });
    const { items } = await h.next('themes');
    assert.equal((await h.next('previewTheme')).id, 'theme file');
    assert.equal(items.length, 2);
    return items[1];
  };
  writeFileSync(join(p.root, 'accent.json'), '{"colors":{"badge.background":"#111","focusBorder":"#222"}}');
  writeFileSync(join(themes, 'base.json'), '{"include":"../accent.json","colors":{"editor.background":"#fdf6e3","focusBorder":"#abc"}}');
  let theme = await preview('{"include":"./base.json","colors":{"focusBorder":"#123456"},"tokenColors":[{"scope":"comment","settings":{"foreground":"#777"}}]}');
  assert.deepEqual([theme.kind, theme.label, theme.source], ['light', 'mine-color-theme.json', 'Theme file']);
  assert.deepEqual(theme.colors, { 'badge.background': '#111111', 'editor.background': '#fdf6e3', focusBorder: '#123456' });
  assert.equal(theme.tokens.comment, '#777777');
  theme = await preview('{"type":"hcDark","colors":{"editor.background":"#fff"}}');
  assert.equal(theme.kind, 'hcDark');
  theme = await preview('{"colors":{}, // new\n}', { path: null });
  assert.equal(theme.kind, 'dark');
  h.send({ type: 'previewThemeFile', path, name: 'mine-color-theme.json', text: '{"colors":' });
  assert.match((await h.next('error')).text, /^Could not preview mine-color-theme\.json\. Invalid theme data/);
  await h.stop();
});

test('extensions preview an installed theme, and the system can choose the theme', async t => {
  const p = project(t);
  mkdirSync(join(p.dir, 'state'), { recursive: true });
  const user = join(p.dir, 'state', 'settings.json');
  writeFileSync(user, JSON.stringify({ 'window.autoDetectColorScheme': true, 'workbench.colorTheme': 'Default Light Modern' }));
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'show', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' }, main: 'test.cjs',
    contributes: { commands: [{ command: 'demo.show', title: 'Show' }] },
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `const v = require('vscode');
    exports.activate = context => context.subscriptions.push(v.commands.registerCommand('demo.show', async (...args) =>
      v.window.showInformationMessage(JSON.stringify(await v.commands.executeCommand('workbench.action.previewColorTheme', ...args) ?? null))));`);
  const h = await launch(t, p, resolve('../examples/paper-theme'), p.dir);
  const { items: [theme], selected } = await h.next('themes');
  assert.equal(selected, undefined);
  const [publisher, name] = theme.source.split('.');
  const show = async (...args) => {
    h.send({ type: 'command', id: 'demo.show', args });
    return h.message();
  };
  assert.equal(await show({ publisher, name, version: '1.0.0' }), theme.id);
  assert.equal((await h.next('previewTheme')).id, theme.id);
  assert.equal(await show({ publisher, name, version: '1.0.0' }, theme.id), theme.id);
  assert.equal(await show({ publisher, name, version: '1.0.0' }, 'Other'), null);
  assert.equal(await show({ publisher: 'someone', name: 'else', version: '1.0.0' }), null);
  // Without the system the setting decides again.
  writeFileSync(user, JSON.stringify({ 'workbench.colorTheme': theme.id }));
  await h.next('previewTheme');
  assert.equal((await h.next('themes')).selected, theme.id);
  await h.stop();
});

test('extensions see the defaults of the settings for themes and formatters', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'defaults', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' }, main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `const v = require('vscode');
    const names = ['window.autoDetectColorScheme', 'workbench.colorTheme', 'workbench.preferredDarkColorTheme', 'workbench.preferredLightColorTheme',
      'workbench.preferredHighContrastColorTheme', 'workbench.preferredHighContrastLightColorTheme', 'editor.defaultFormatter'];
    exports.activate = () => v.window.showInformationMessage(JSON.stringify(names.map(name => v.workspace.getConfiguration().inspect(name).defaultValue)));`);
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), [false, 'Default Dark Modern', 'Default Dark Modern', 'Default Light Modern',
    'Default High Contrast', 'Default High Contrast Light', null]);
  await h.stop();
});
