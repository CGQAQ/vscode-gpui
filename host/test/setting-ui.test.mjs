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
  const groups = {
    '[rust][typescript]': { 'fixtureUi.width': 6 },
    '[go][rust]': { 'fixtureUi.width': 9 },
  };
  writeFileSync(file, JSON.stringify({ '[rust]': { 'fixtureUi.width': 7 }, ...groups }));
  assert.equal((await h.next('message')).text, 'Fixture width 7');
  writeFileSync(file, JSON.stringify(groups));
  assert.equal((await h.next('message')).text, 'Fixture width 9');
  // Reordering without changing any value is significant for overlapping groups.
  const reversed = Object.fromEntries(Object.entries(groups).reverse());
  writeFileSync(file, JSON.stringify(reversed));
  assert.equal((await h.next('message')).text, 'Fixture width 6');
  delete reversed['[rust][typescript]']['fixtureUi.width'];
  writeFileSync(file, JSON.stringify(reversed));
  assert.equal((await h.next('message')).text, 'Fixture width 9');
  writeFileSync(file, '{}');
  assert.equal((await h.next('message')).text, 'Fixture width 4');
});
