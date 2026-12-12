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
