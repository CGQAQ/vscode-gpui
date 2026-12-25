import test from 'node:test';
import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { mkdirSync, writeFileSync } from 'node:fs';
import { launch, project } from './helpers.mjs';
import { partOfResults } from '../src/search-result.mjs';

test('a part of the results begins with the name of its file', () => {
  const text = '2 results - 2 files\n\na.rs:\n  1: one\n\nb.rs:\n  2  two\n\n  9: nine\n';
  const lines = text.split('\n');
  const part = (first, last) => {
    const { text, rows } = partOfResults(lines.join('\n'), first, last);
    const names = text.split('\n');
    const all = rows(names.map(line => [line]));
    all.forEach((row, at) => assert.ok(!row.length || row[0] === lines[at]));
    return names;
  };
  assert.deepEqual(part(0, 9), lines);
  assert.deepEqual(part(3, 4), ['a.rs:', '  1: one', '']);
  assert.deepEqual(part(8, 20), lines.slice(5));
  assert.deepEqual(part(1, 2), ['2 results - 2 files', '', 'a.rs:']);
  assert.equal(partOfResults(text, 3, 4).rows(undefined), undefined);
  // Only the last lines above count, and the name.
  lines.splice(4, 0, ...Array.from({ length: 5000 }, (_, i) => `  ${i}: more`));
  const long = part(4000, 4010);
  assert.equal(long[0], 'a.rs:');
  assert.equal(long.length, 1 + 1000 + 11);
  assert.equal(long.at(-1), lines[4010]);
});

test('colors deep inside of long results', async t => {
  const p = project(t), root = resolve(p.dir, 'results');
  mkdirSync(root);
  writeFileSync(resolve(root, 'package.json'), JSON.stringify({
    name: 'results', publisher: 'gpui', version: '1.0.0', engines: { vscode: '^1.100.0' },
    contributes: {
      languages: [{ id: 'search-result' }],
      grammars: [{ language: 'search-result', scopeName: 'text.results', path: './results.json' }],
    },
  }));
  writeFileSync(resolve(root, 'results.json'), JSON.stringify({
    scopeName: 'text.results',
    patterns: [{
      begin: '^(?!\\s).*\\.num:$', end: '^(?!\\s)', beginCaptures: { 0: { name: 'string' } },
      patterns: [{ match: '\\d+', name: 'constant.numeric' }],
    }],
  }));
  const h = await launch(t, p, root);
  const block = ['a.num:', '  1: 22 33', '', 'b.txt:', '  1: 22 33', ''];
  const count = 20_000;
  const doc = { type: 'document', languageId: 'search-result', path: resolve(p.root, 'found'), active: true,
    explicitLanguage: true, text: Array(count).fill(block.join('\n')).join('\n'), version: 1, dirty: true };
  h.send(doc);
  const first = 6 * (count - 5);
  h.send({ type: 'semanticTokens', path: doc.path, version: 1, session: 1,
    start: { line: first + 1, character: 0 }, end: { line: first + 11, character: 0 } });
  const { legend, data } = await h.next('semanticTokens');
  let line = 0, column = 0;
  const spans = [];
  for (let i = 0; i < data.length; i += 5) {
    line += data[i];
    column = (data[i] ? 0 : column) + data[i + 1];
    if (legend[data[i + 3]] !== '@tm/0/#D4D4D4') spans.push([line - first, column, data[i + 2]]);
  }
  assert.deepEqual(spans, [[1, 2, 1], [1, 5, 2], [1, 8, 2], [6, 0, 6], [7, 2, 1], [7, 5, 2], [7, 8, 2]]);
  await h.stop();
});
