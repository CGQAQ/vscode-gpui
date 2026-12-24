import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { fsPath, launch, project } from './helpers.mjs';

const fixture = fileURLToPath(new URL('./references-fixture/', import.meta.url));
const a = 'greet print\nmain greet\n', b = '  other greet greet\n';

async function start(t, settings) {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings ?? {}));
  p.env = { CODE_GPUI_BUILTIN_EXTENSIONS: 'references-view' };
  const [first, second] = ['a.txt', 'b.txt'].map(name => join(p.root, name));
  writeFileSync(first, a);
  writeFileSync(second, b);
  const h = await launch(t, p, fixture);
  const position = { line: 0, character: 1 };
  h.send({ type: 'document', languageId: 'plaintext', path: first, version: 1, text: a, active: true, dirty: false,
    activePosition: position, anchor: position });
  // The newest state of the tree that fits.
  const until = async test => {
    for (;;) {
      const { tree } = await h.next('tree');
      if (test(tree)) return tree;
    }
  };
  const labels = tree => tree.rows.map(row => '  '.repeat(row.depth) + row.label);
  const act = (tree, label, action) => h.send({ type: 'treeAction', id: tree.id, action, version: tree.version,
    handle: tree.rows.find(row => row.label === label).handle });
  return { h, first, until, labels, act };
}

test('references appear in a tree with files, highlighted names and a history', async t => {
  const { h, first, until, labels, act } = await start(t);
  h.command('references-view.findReferences');
  let tree = await until(tree => tree.rows.length === 4 && tree.message);
  assert.equal(tree.title, 'References');
  assert.deepEqual(tree.message, [{ plain: '4 results in 2 files' }]);
  assert.deepEqual(labels(tree), ['a.txt', '  greet print', '  main greet', 'b.txt']);
  assert.deepEqual(tree.rows[0].icon, { file: fsPath(first) });
  assert.deepEqual(tree.rows[2].highlights, [[5, 10]]);
  assert.equal(tree.rows[1].icon, undefined);
  act(tree, 'b.txt', 'toggle');
  tree = await until(tree => tree.rows.length === 6);
  assert.deepEqual(labels(tree).slice(4), ['  other greet greet', '  other greet greet']);
  assert.deepEqual(tree.rows.slice(4).map(row => row.highlights), [[[6, 11]], [[12, 17]]]);
  h.command('references-view.clear');
  tree = await until(tree => tree.message?.[0].plain.startsWith('No results.') && tree.rows.length === 1);
  assert.deepEqual(labels(tree), ['greet']);
  assert.equal(tree.rows[0].description, 'a.txt • references');
  await h.stop();
});

test('calls and types appear in the same tree', async t => {
  const { h, until, labels, act } = await start(t);
  h.command('references-view.showCallHierarchy');
  let tree = await until(tree => tree.rows.length === 4);
  assert.equal(tree.title, 'Callers Of');
  assert.deepEqual(labels(tree), ['greet', '  main', '  other', '  other']);
  assert.deepEqual([tree.rows[0].icon.glyph.id, tree.rows[0].icon.glyph.color], ['symbol-function', 'symbolIcon.functionForeground']);
  h.command('references-view.showOutgoingCalls');
  tree = await until(tree => tree.title === 'Calls From' && tree.rows.length === 2);
  assert.deepEqual(labels(tree), ['greet', '  print']);
  h.command('references-view.showTypeHierarchy');
  tree = await until(tree => tree.rows[0]?.icon?.glyph.id === 'symbol-class' && tree.rows.length > 1);
  assert.deepEqual([tree.title, labels(tree)], ['Subtypes Of', ['greet', '  print']]);
  act(tree, 'print', 'open');
  await h.stop();
});

test('references above a line open in the view when the setting says so', async t => {
  for (const place of ['peek', 'view']) {
    const { h, first, until, labels } = await start(t, { 'references.preferredLocation': place });
    await h.next('refreshCodeLenses');
    h.send({ type: 'codeLenses', session: 1, path: first, version: 1 });
    const { items } = await h.next('codeLenses');
    assert.deepEqual(items.map(item => item.title), ['4 references']);
    h.send({ type: 'runCodeLens', session: 1, index: 0 });
    if (place === 'view') {
      const tree = await until(tree => tree.message);
      assert.deepEqual([tree.title, labels(tree)], ['References', ['a.txt', 'b.txt']]);
    } else {
      const shown = await h.next('showLocations');
      assert.equal(shown.path, first);
      h.result(shown);
    }
    await h.stop();
  }
});
