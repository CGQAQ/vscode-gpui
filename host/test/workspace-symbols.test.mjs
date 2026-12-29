import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function setup(t) {
  const p = project(t);
  const path = resolve(p.root, 'symbols.js');
  writeFileSync(path, '// Symbols\nexport function greet() {}\n');
  const h = await launch(t, p, resolve('test/workspace-symbol-fixture'));
  const request = (session, query) => h.send({ type: 'workspaceSymbols', session, query });
  const ask = async (session, query) => {
    request(session, query);
    const result = await h.next('workspaceSymbols');
    assert.equal(result.session, session);
    return result.items;
  };
  const accept = async (session, index = 0) => {
    h.send({ type: 'resolveWorkspaceSymbol', session, index });
    const result = await h.next('workspaceSymbol');
    assert.equal(result.session, session);
    return result.item;
  };
  return { h, path, request, ask, accept };
}

test('workspace symbols merge providers and preserve lazy identity across a separate API query', async t => {
  const { h, path, ask, accept } = await setup(t);
  const start = { line: 0, character: 0 };
  const item = { name: 'greet', kind: 11, container: 'demo', path, start, end: start };
  // Without a text they are in the order of their names.
  assert.deepEqual(await ask(1, ''), [
    item,
    { name: 'Symbols', kind: 1, path, start: { line: 0, character: 3 }, end: { line: 0, character: 10 } },
  ]);
  h.command('test.workspaceSymbolApi');
  assert.deepEqual(await h.message(), [
    ['Symbols', 1, true, true, 'file', 3],
    ['greet', 11, true, true, 'file', null],
    ['remote', 1, true, true, 'mem', 3],
  ]);
  assert.deepEqual(await accept(1, 0), {
    ...item, start: { line: 1, character: 16 }, end: { line: 1, character: 21 },
  });
  assert.equal(await accept(1, 0), null);
  await h.stop();
});

test('Show All Symbols supports fuzzy names, containers, eager locations and bounded results', async t => {
  const { h, path, ask, accept } = await setup(t);
  h.command('test.showAllSymbols');
  await h.next('showAllSymbols');
  assert.deepEqual((await ask(1, 'grt demo')).map(s => s.name), ['greet']);
  assert.deepEqual(await ask(2, 'grt nowhere12345'), []);
  // The path counts from the folder of the workspace on.
  assert.deepEqual((await ask(5, 'grt symbols.js')).map(s => s.name), ['greet']);
  assert.deepEqual(await ask(6, `grt ${dirname(path)}`), []);
  // Quick Open leaves out what is in something else, but keeps classes and files.
  h.send({ type: 'workspaceSymbols', session: 7, query: 'greet', global: true });
  assert.deepEqual((await h.next('workspaceSymbols')).items, []);
  h.send({ type: 'workspaceSymbols', session: 8, query: 'rank', global: true });
  assert.equal((await h.next('workspaceSymbols')).items.length, 2);
  const ranked = await ask(3, 'rank');
  assert.deepEqual(ranked.map(s => s.name), ['rank', 'aRank']);
  assert.deepEqual(await accept(3), ranked[0]);
  const large = await ask(4, 'large');
  assert.equal(large.length, 500);
  assert.ok(large.every(symbol => symbol.name.length === 512));
  await h.stop();
});

test('acceptance validates resolved locations and handles removed providers', async t => {
  const { h, path, ask, accept } = await setup(t);
  const [moved] = await ask(1, 'moved');
  assert.notEqual(moved.path, path);
  assert.equal((await accept(1)).path, path);
  await ask(2, 'blocked');
  assert.equal(await accept(2), null);
  await ask(3, 'gone');
  assert.equal(await accept(3), null);
  await ask(4, 'greet');
  assert.equal(await accept(4, 100), null);
  await ask(5, 'greet');
  h.command('test.disposeWorkspaceSymbols');
  assert.equal(await h.message(), 'disposed');
  assert.equal(await accept(5), null);
  assert.deepEqual(await ask(6, ''), []);
  await h.stop();
});

test('superseding a search or dismissing a resolution cancels work without stale replies', async t => {
  const { h, request, ask, accept } = await setup(t);
  request(1, 'wait');
  assert.equal(await h.message(), 'waiting');
  await ask(2, 'slow');
  assert.equal(await h.message(), 'cancelled');
  h.send({ type: 'resolveWorkspaceSymbol', session: 2, index: 0 });
  assert.equal(await h.message(), 'waiting');
  h.send({ type: 'dismissWorkspaceSymbols', session: 2 });
  assert.equal(await h.message(), 'cancelled');
  await ask(3, 'greet');
  h.send({ type: 'dismissWorkspaceSymbols', session: 2 });
  assert.equal((await accept(3)).name, 'greet');
  await h.stop();
});
