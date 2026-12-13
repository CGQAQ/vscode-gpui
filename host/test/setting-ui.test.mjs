import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { project, launch } from './helpers.mjs';

test('contributed setting metadata matches live language-specific configuration changes', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test/setting-ui-fixture'));
  const { ready } = h;
  const settings = ready.preferences.filter(s => s.owner === 'fixture.setting-ui');
  assert.equal(settings.length, 6);
  assert.equal(settings[0].help, 'Width of the editor ruler.');
  h.command('fixtureUi.inspect');
  assert.equal((await h.next('message')).text, 'Fixture width 4');
  mkdirSync(join(p.root, '.vscode'));
  const file = join(p.root, '.vscode/settings.json');
  writeFileSync(file, JSON.stringify({ '[rust]': { 'fixtureUi.width': 7 } }));
  assert.equal((await h.next('message')).text, 'Fixture width 7');
  writeFileSync(file, '{}');
  assert.equal((await h.next('message')).text, 'Fixture width 4');
});
