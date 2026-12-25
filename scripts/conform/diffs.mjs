// The short examples for comparisons of texts, with what both algorithms find.
// diffs.mjs OUT
import { existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
const fixtures = resolve(import.meta.dirname, '../../host/.cache/microsoft-vscode-c1c08d4/src/vs/editor/test/node/diffing/fixtures');
const most = 8000;
const read = (dir, start) => {
  const name = readdirSync(dir).find(name => name.startsWith(start));
  return readFileSync(join(dir, name), 'utf8').replace(/\r\n?/g, '\n');
};
// Lines and columns from zero.
const numbers = text => text.match(/\d+/g).map(n => n - 1);
const hunks = list => list.map(h => {
  const marks = h.innerChanges?.map(m => [...numbers(m.originalRange), ...numbers(m.modifiedRange)]);
  return { lines: [...numbers(h.originalRange), ...numbers(h.modifiedRange)], ...marks && { marks } };
});
const cases = [];
for (const name of existsSync(fixtures) ? readdirSync(fixtures).sort() : []) {
  const dir = join(fixtures, name), [old, now] = ['1.', '2.'].map(start => read(dir, start));
  if (old.length + now.length > most) continue;
  const [advanced, legacy] = ['advanced', 'legacy'].map(kind => JSON.parse(read(dir, kind + '.expected')));
  const moves = advanced.moves?.map(m => ({ lines: [...numbers(m.originalRange), ...numbers(m.modifiedRange)], changes: hunks(m.changes) }));
  cases.push({ name, ...name.includes('trimws') && { trim: true }, old, new: now, advanced: hunks(advanced.diffs), ...moves && { moves }, legacy: hunks(legacy.diffs) });
}
if (!cases.length) throw Error('The sources of VS Code are missing: ' + fixtures);
const notice = 'From the unit tests of Code - OSS, Copyright (c) Microsoft Corporation, MIT License. See host/CODE-OSS-LICENSE.txt.';
writeFileSync(process.argv[2], `{"notice": ${JSON.stringify(notice)},\n"cases": [\n${cases.map(c => JSON.stringify(c)).join(',\n')}\n]}\n`);
console.log(cases.length, 'comparisons');
