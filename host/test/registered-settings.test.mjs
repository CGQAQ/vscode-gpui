import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const read = path => JSON.parse(readFileSync(resolve(import.meta.dirname, '..', path), 'utf8'));
// `npm run settings` writes it for the Settings page.
const list = read('../src/workbench/settings/registered.json');
const system = { win32: 'windows', darwin: 'mac' }[process.platform] ?? 'linux';
const facts = Object.fromEntries(Object.entries(list).map(([key, { mac, linux, ...fact }]) => [key, { ...fact, ...{ windows: {}, mac, linux }[system] }]));

test('the page and extensions know the same settings of VS Code', () => {
  const core = { ...read('dist/schemas/core-settings.json'), ...read('dist/schemas/git-settings.json') };
  const wrong = Object.entries(facts).filter(([key, fact]) => core[key] && fact.scope && fact.scope !== (core[key].scope ?? 'window')).map(([key]) => key);
  assert.deepEqual(wrong, []);
});

test('extensions read the usual values of VS Code', async t => {
  const keys = Object.keys(facts).filter(key => 'default' in facts[key] && !facts[key].without?.includes(system));
  const p = project(t), h = await launch(t, p, resolve('test/configuration-fixture'));
  h.send({ type: 'command', id: 'conf.read', args: [keys] });
  const { values } = await h.message();
  const wrong = {};
  // The extension of this test hides more files.
  facts['files.exclude'].default['**/*.made'] = true;
  keys.forEach((key, i) => {
    try { assert.deepEqual(values[i], facts[key].default); }
    catch { wrong[key] = [values[i], facts[key].default]; }
  });
  assert.deepEqual(wrong, {});
  await h.stop();
});
