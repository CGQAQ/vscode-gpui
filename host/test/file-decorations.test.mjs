import assert from 'node:assert/strict';
import { test } from 'node:test';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

async function setup(t) {
  const p = project(t);
  const h = await launch(t, p, resolve('test/file-decoration-fixture'));
  h.command('decoration.start');
  assert.equal((await h.next('fileDecorationProviders')).enabled, true);
  const change = (...args) => h.send({ type: 'command', id: 'decoration.change', args });
  const watch = (version, paths) => h.send({ type: 'fileDecorations', version, paths });
  async function snapshot(version, path, badge) {
    for (;;) {
      const update = await h.next('fileDecorations');
      const entries = new Map(update.entries.map(item => [item.path, item]));
      if (update.version === version && entries.get(path)?.badge === badge) return entries;
    }
  }
  return { h, p, change, watch, snapshot };
}

test('file badges, colors, propagation, provider merge, selective changes and disposal', async t => {
  const { h, p, change, watch, snapshot } = await setup(t);
  watch(1, [p.root, p.path]);
  const first = await snapshot(1, p.path, 'D');
  assert.deepEqual(first.get(p.path), {
    path: p.path, badge: 'D', tooltip: 'Review test.js', color: 'editorWarning.foreground',
  });
  assert.equal(first.get(p.root).badge, '●');
  change('test.js', 'A');
  await snapshot(1, p.path, 'A');
  h.command('decoration.extra');
  // The newest provider comes first.
  const combined = await snapshot(1, p.path, '2, A');
  assert.equal(combined.get(p.path).tooltip, 'Another provider • Review test.js');
  change('reset');
  await snapshot(1, p.path, '2, D');
  h.command('decoration.stop');
  await snapshot(1, p.path, 'D');
  change('test.js', '');
  assert.equal((await snapshot(1, p.path, undefined)).size, 0);
  h.command('decoration.stop');
  assert.equal((await h.next('fileDecorationProviders')).enabled, false);
  await h.stop();
});

test('collapsed folders can inherit reported children, and updates follow viewport versions', async t => {
  const { h, p, change, watch, snapshot } = await setup(t);
  const folder = join(p.root, 'src');
  const child = join(folder, 'item.ts');
  watch(1, [folder]);
  change('src/item.ts', 'U');
  const first = await snapshot(1, folder, '●');
  assert.equal(first.has(child), false);
  watch(2, [folder, child]);
  const expanded = await snapshot(2, child, 'U');
  assert.equal(expanded.get(child).tooltip, 'Review src/item.ts');
  watch(3, [folder]);
  await snapshot(3, folder, '●');
  watch(2, [child]);
  change('src/item.ts', '');
  assert.equal((await snapshot(3, folder, undefined)).size, 0);
  await h.stop();
});

test('things that are no files have marks, and a folder with some in it has only a dot', async t => {
  const { h, p, change, watch, snapshot } = await setup(t);
  const [shelf, book] = ['memo:/shelf', 'memo:/shelf/book?page%3D2'];
  watch(1, [shelf, book, 'no address', p.path]);
  await snapshot(1, p.path, 'D');
  change(book, 'B');
  const found = await snapshot(1, book, 'B');
  assert.equal(found.get(book).inside, undefined);
  assert.deepEqual(found.get(shelf), {
    path: shelf, badge: '●', color: 'editorWarning.foreground', tooltip: 'Contains emphasized items', inside: true,
  });
  change(shelf, 'S');
  await new Promise(resolve => setTimeout(resolve, 100));
  watch(2, [shelf]);
  assert.equal((await snapshot(2, shelf, '●')).size, 1);
  change(book, '');
  assert.equal((await snapshot(2, shelf, 'S')).get(shelf).tooltip, 'Review memo:/shelf');
  await h.stop();
});

test('replacing an in-flight result cancels it and never restores an obsolete badge', async t => {
  const { h, p, change, watch, snapshot } = await setup(t);
  watch(1, [p.path]);
  await snapshot(1, p.path, 'D');
  change('test.js', 'slow');
  assert.equal(await h.message(), 'waiting');
  change('test.js', 'Q');
  await snapshot(1, p.path, 'Q');
  await new Promise(resolve => setTimeout(resolve, 250));
  change('stats');
  assert.equal((await h.message()).cancelled, 1);
  watch(2, [p.path]);
  assert.equal((await h.next('fileDecorations')).entries[0].badge, 'Q');
  await h.stop();
});
