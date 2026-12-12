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
  const combined = await snapshot(1, p.path, 'A, 2');
  assert.equal(combined.get(p.path).tooltip, 'Review test.js • Another provider');
  change('reset');
  await snapshot(1, p.path, 'D, 2');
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
