import assert from 'node:assert/strict';
import test from 'node:test';
import { resolve } from 'node:path';
import { project, launch } from './helpers.mjs';

const fixture = resolve('test/move-views-fixture');
const extensionId = 'fixture.move-views';
const container = 'workbench.view.extension.move.right';
const show = (h, viewId, tree) => h.send({ type: 'showContributedView', extensionId, viewId, tree });
const inspect = h => {
  h.command('move.inspect');
  return h.message();
};

test('moving a live webview preserves the handle, messages and visibility across sides', async t => {
  const h = await launch(t, project(t), fixture);
  const catalog = await h.next('secondaryViews');
  assert.deepEqual(catalog.views, [{ viewId: 'move.page', title: 'Live Page', extensionId, container }]);
  assert.deepEqual(catalog.primary.map(v => [v.viewId, v.tree]), [['move.tree', true], ['move.other', true]]);
  assert.ok(catalog.declared.includes('move.hidden'));
  show(h, 'move.page', false);
  const { id, secondary } = await h.next('panel');
  assert.ok(secondary);
  h.send({ type: 'panelFocus', secondary: id });
  const first = await inspect(h);
  assert.ok(first.page);
  h.send({ type: 'panelFocus', sidebar: id });
  h.command('move.page.focus');
  assert.equal((await h.next('reveal')).id, id);
  assert.deepEqual(await inspect(h), first);
  h.command('move.mutate');
  assert.deepEqual(await h.next('postMessage'), { type: 'postMessage', id, message: { increment: true } });
  h.send({ type: 'panelFocus', sidebar: null });
  assert.equal((await inspect(h)).page, false);
  h.send({ type: 'panelFocus', secondary: id });
  const last = await inspect(h);
  assert.equal(last.resolves, 1);
  assert.deepEqual(last.changes.slice(-2), [['move.page', false], ['move.page', true]]);
  h.command('move.hide');
  assert.deepEqual((await h.next('secondaryViews')).views,
    [{ viewId: 'move.hidden', title: 'Hidden', extensionId, container, tree: true }]);
  await h.stop();
});

test('two visible trees swap positions without spurious visibility changes and dispose independently', async t => {
  const h = await launch(t, project(t), fixture);
  const open = async id => {
    show(h, id, true);
    while (true) {
      const { tree } = await h.next('tree');
      if (tree.id === id && tree.rows.length > 0) return tree;
    }
  };
  const files = await open('move.tree');
  h.send({ type: 'panelFocus', secondaryTree: 'move.tree' });
  await open('move.other');
  h.send({ type: 'panelFocus', tree: 'move.other', secondaryTree: 'move.tree' });
  const both = await inspect(h);
  assert.equal(both.left && both.other, true);
  h.send({ type: 'treeAction', action: 'menu', id: files.id, token: files.token, command: 'move.treeAction' });
  assert.equal((await h.next('message')).text, 'Tree action true');
  h.send({ type: 'panelFocus', tree: 'move.tree', secondaryTree: 'move.other' });
  assert.deepEqual(await inspect(h), both);
  h.send({ type: 'panelFocus', secondaryTree: 'move.other' });
  const right = await inspect(h);
  assert.deepEqual([right.left, right.other], [false, true]);
  h.command('move.remove');
  assert.equal((await h.next('disposeTree')).id, 'move.tree');
  h.send({ type: 'panelFocus', tree: 'move.tree', secondaryTree: 'move.other' });
  assert.equal((await inspect(h)).other, true);
  await h.stop();
});

test('native placement rejects a different owner, changed type and hidden view before resolving', async t => {
  const h = await launch(t, project(t), fixture);
  for (const args of [{ extensionId: 'old.owner' }, { tree: true }, { viewId: 'move.hidden', tree: true }]) {
    h.send({ type: 'showContributedView', extensionId, viewId: 'move.page', tree: false, ...args });
    assert.equal((await h.next('viewOpenFailed')).viewId, args.viewId || 'move.page');
    assert.match((await h.next('error')).text, /View (changed|is unavailable)/);
  }
  assert.equal((await inspect(h)).resolves, 0);
  await h.stop(/Error: View (changed|is unavailable)/g);
});
