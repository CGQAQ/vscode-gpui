import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { setTimeout as wait } from 'node:timers/promises';
import { launch, project } from './helpers.mjs';

const lines = ['bird', 'bird.rare', 'egg', 'number', 'number.static', 'comment', 'label', 'unknown'];

/** How each of the lines looks. */
async function looks(t, languageId, settings = {}) {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  p.env = { CODE_GPUI_COLOR_THEME: JSON.stringify(['Types', 'dark']) };
  const h = await launch(t, p, resolve('test/semantic-types-fixture'));
  h.send({ type: 'document', path: p.path, version: 1, text: lines.join('\n'), active: true, dirty: true, languageId, explicitLanguage: true });
  const range = { start: { line: 0, character: 0 }, end: { line: lines.length - 1, character: lines.at(-1).length } };
  for (let session = 1; ; session++) {
    h.send({ type: 'semanticTokens', session, path: p.path, version: 1, ...range });
    const reply = await h.next('semanticTokens', 'refreshSemanticTokens');
    // The provider can be later than the document.
    if (reply.type !== 'semanticTokens' || (!reply.legend.length && session < 100)) {
      await wait(50);
      continue;
    }
    await h.stop();
    const shown = {};
    let line = 0;
    for (let i = 0; i < reply.data.length; i += 5) shown[lines[line += reply.data[i]]] = reply.legend[reply.data[i + 3]];
    return shown;
  }
}

test('types and modifiers of extensions get the colors that the theme has for them', async t => {
  const usual = { bird: '@tm/0/#111111', 'bird.rare': '@tm/2/#111111', egg: '@tm/0/#222222', number: '@tm/0/#444444',
    'number.static': '@tm/4/#444444', comment: '@tm/1/#555555', label: 'variable', unknown: 'unknown' };
  assert.deepEqual(await looks(t, 'plaintext'), usual);
  // Some rules are for one language.
  assert.deepEqual(await looks(t, 'other'), { ...usual, egg: '@tm/0/#333333', number: 'number', 'number.static': '@tm/4/number' });
});

test('the user can change the colors of semantic tokens, also for one theme', async t => {
  const shown = await looks(t, 'plaintext', { 'editor.semanticTokenColorCustomizations': {
    rules: { egg: '#666666', 'bird.rare': { bold: false } }, '[Types]': { rules: { 'number:plaintext': '#777777' } },
    '[Another]': { rules: { comment: '#888888' } } } });
  assert.deepEqual([shown.egg, shown.number, shown['bird.rare'], shown.comment], ['@tm/0/#666666', '@tm/0/#777777', '@tm/0/#111111', '@tm/1/#555555']);
});
