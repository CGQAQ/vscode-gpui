import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { renewed } from '../src/old-settings.mjs';

// The window has the same cases.
const cases = JSON.parse(readFileSync(new URL('./old-settings-fixture.json', import.meta.url), 'utf8'));

for (const [name, old, now] of cases) {
  test('old settings: ' + name, () => {
    const copy = structuredClone(old);
    assert.deepEqual(renewed(old), now);
    // What was read stays the same, so that a change of the file is found.
    assert.deepEqual(old, copy);
    assert.deepEqual(renewed(now), now);
  });
}

test('old settings can be inside of others', () => {
  const old = { editor: { wordWrap: true, renderIndentGuides: false, tabSize: 2 }, '[css]': { editor: { lineNumbers: false } } };
  assert.deepEqual(renewed(old), {
    editor: { tabSize: 2 }, 'editor.wordWrap': 'on', 'editor.guides.indentation': false,
    '[css]': { editor: {}, 'editor.lineNumbers': 'off' },
  });
});
