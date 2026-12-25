import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import test from 'node:test';
import { createOffers } from '../src/offers.mjs';
import { launch, project } from './helpers.mjs';

test('conditions know which providers the open document has', async t => {
  const p = project(t), h = await launch(t, p, resolve('test/lens-fixture'));
  const has = async (name, languageId) => {
    h.send({ type: 'document', path: resolve(p.root, name), version: 1, text: 'x\n', active: true, dirty: true, languageId, explicitLanguage: true });
    const { names } = await h.next('editorPlaces');
    return names.includes('editorHasCodeLensProvider');
  };
  assert.equal(await has('lenses.js', 'javascript'), true);
  assert.equal(await has('notes.txt', 'plaintext'), false);
});

test('a provider counts until it is gone', () => {
  const calls = [], note = name => (...args) => calls.push([name, ...args]);
  const offers = createOffers(registry => [...registry.keys()]);
  let changes = 0;
  offers.onChange(() => changes++);
  const services = offers.watch({ $registerInlayHintsProvider: note('hints'), $unregister: note('gone'), $other: note('other') });
  assert.equal(offers.contexts({}).editorHasInlayHintsProvider, false);
  services.$registerInlayHintsProvider(4, ['*'], true, 5);
  services.$other(1);
  assert.equal(offers.contexts({}).editorHasInlayHintsProvider, true);
  assert.equal(offers.contexts(undefined).editorHasInlayHintsProvider, false);
  services.$unregister(4);
  assert.equal(offers.contexts({}).editorHasInlayHintsProvider, false);
  assert.deepEqual([calls, changes], [[['hints', 4, ['*'], true, 5], ['other', 1], ['gone', 4]], 1]);
});
