// Extensions find the search program where VS Code has its own.
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { searchPrograms } from '../build-search.mjs';
import { launch, project } from './helpers.mjs';

const places = searchPrograms(process.platform, process.arch).map(file => resolve(file));

test('every name of the package tells where the program is', async t => {
  const p = project(t);
  mkdirSync(join(p.root, 'node_modules/other'), { recursive: true });
  for (const [file, text] of [
    ['a.txt', 'one\n// TODO two\n'], ['b.txt', 'TODOS\n'], ['c.txt', 'x TODO\nTODO y\n'],
    ['node_modules/other/d.txt', 'TODO\n'], ['.gitignore', 'node_modules\n'],
  ]) writeFileSync(join(p.root, file), text);
  mkdirSync(join(p.root, '.git'));
  const h = await launch(t, p, resolve('test/search-program-fixture'));
  h.send({ type: 'command', id: 'finder.report', args: [] });
  const { modules, found, lines } = await h.message();
  assert.deepEqual(modules.map(path => resolve(path).toLowerCase()), [0, 0, 1].map(i => places[i].toLowerCase()));
  // The app puts the program there, so a host on its own has none.
  const built = places.filter(existsSync);
  assert.deepEqual(found.map(path => resolve(path).toLowerCase()), built.map(path => path.toLowerCase()));
  assert.deepEqual(lines, built.map(() => ['a.txt:2 // TODO two', 'c.txt:1 x TODO', 'c.txt:2 TODO y']));
});
