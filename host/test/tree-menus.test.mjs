import assert from 'node:assert/strict';
import test from 'node:test';
import { resolve, join } from 'node:path';
import { writeFileSync } from 'node:fs';
import { project, launch } from './helpers.mjs';

async function fixture(t, companion = false) {
  const p = project(t);
  const roots = [resolve('test/tree-menu-fixture')];
  if (companion) {
    // A separate extension contributes to the provider's tree. Its lazy
    // activation invalidates the menu before the command can run.
    writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
      publisher: 'local', name: 'tree-contribution', version: '1.0.0',
      engines: { vscode: '^1.90.0' }, main: 'extra.cjs',
      contributes: {
        commands: [{ command: 'extra.act', title: 'Extra' }],
        menus: { 'view/item/context': [{ command: 'extra.act', when: 'view == tools.list && !tools.locked' }] },
      },
    }));
    writeFileSync(join(p.dir, 'extra.cjs'), `
      const v = require('vscode');
      exports.activate = async () => {
        v.commands.registerCommand('extra.act', () => v.window.showInformationMessage('"unexpected"'));
        await v.commands.executeCommand('setContext', 'tools.locked', true);
      };`);
    roots.push(p.dir);
  }
  const h = await launch(t, p, ...roots);
  const next = async () => {
    for (;;) {
      const { tree } = await h.next('tree');
      if (tree.rows.length === 3) return tree;
    }
  };
  const invoke = (tree, command, index) => h.send({
    type: 'treeAction', action: 'menu', id: tree.id, token: tree.token,
    handle: tree.rows[index]?.handle, command,
  });
  h.command('tools.list.focus');
  return { h, tree: await next(), next, invoke };
}

test('tree item and title menus share scoped tables and preserve the original provider element', async t => {
  const { h, tree, next, invoke } = await fixture(t);
  const [title, item, group] = tree.actions;
  assert.deepEqual(tree.rows.map(row => row.menu), [1, 1, 2]);
  assert.deepEqual(title.primary.map(entry => entry.id), ['tools.favorite']);
  assert.deepEqual(title.context.map(entry => entry.id), ['tools.focused']);
  assert.deepEqual(item.primary.map(entry => entry.iconId), ['edit', 'play']);
  assert.ok(item.primary.every(entry => entry.enabled && entry.icon));
  assert.equal(item.context[0].id, 'tools.copy');
  assert.equal(item.context[1].title, 'More');
  assert.deepEqual(item.context[1].children.map(entry => entry.id), ['tools.inspect']);
  assert.deepEqual(group.context.map(entry => entry.id), ['tools.group']);
  // Existing row commands and focus stay independent from menu commands.
  h.send({ type: 'treeAction', id: tree.id, action: 'open', handle: tree.rows[0].handle });
  assert.equal((await h.message())[0], 'open');
  assert.equal((await next()).selected, tree.rows[0].handle);
  for (const id of ['edit', 'run', 'copy', 'inspect']) {
    invoke(tree, 'tools.' + id, 1);
    assert.deepEqual(await h.message(), [id, 'Check', true, 0, 'Build']);
  }
  invoke(tree, 'tools.focused');
  assert.deepEqual(await h.message(), ['focused', 'Build', true, 0, 'Build']);
  await h.stop();
});

test('setContext updates visible actions and invalidates hidden and disabled native callbacks', async t => {
  const { h, tree, invoke } = await fixture(t);
  h.command('tools.lock');
  const update = await h.next('treeMenus');
  assert.equal(update.token, tree.token);
  assert.equal(update.actions[1].primary.length, 1);
  assert.equal(update.actions[1].primary[0].enabled, 0);
  assert.deepEqual(update.actions[1].context.map(entry => entry.id), ['tools.copy']);
  for (const id of ['edit', 'inspect', 'run', 'wrong', 'group', 'focused']) invoke(tree, 'tools.' + id, 0);
  invoke(tree, 'tools.copy', 1);
  assert.deepEqual(await h.message(), ['copy', 'Check', true, 0, null]);
  await h.stop();
});

test('reused handles, inactive views and provider disposal cannot redirect a stale menu action', async t => {
  const { h, tree, next, invoke } = await fixture(t);
  h.command('tools.replace');
  const replacement = await next();
  assert.equal(tree.rows[0].handle, replacement.rows[0].handle);
  assert.notEqual(tree.token, replacement.token);
  invoke(tree, 'tools.run', 0);
  invoke(replacement, 'tools.edit', 1);
  assert.deepEqual(await h.message(), ['edit', 'Check', true, 1, null]);
  h.send({ type: 'panelFocus', tree: null });
  invoke(replacement, 'tools.edit', 1);
  h.command('tools.dispose');
  assert.equal((await h.next('disposeTree')).id, tree.id);
  invoke(replacement, 'tools.run', 0);
  h.command('tools.done');
  assert.equal(await h.message(), 'done');
  await h.stop();
});

test('activation rechecks menu conditions before invoking a separate contribution', async t => {
  const { h, tree, invoke } = await fixture(t, true);
  invoke(tree, 'extra.act', 0);
  assert.equal((await h.next('treeMenus')).token, tree.token);
  invoke(tree, 'tools.copy', 0);
  assert.deepEqual(await h.message(), ['copy', 'Build', true, 0, null]);
  await h.stop();
});

test('trees default to single selection and keep opening rows on modifier clicks', async t => {
  const { h, tree, next } = await fixture(t);
  for (const [index, modifier] of ['toggle', 'range'].entries()) {
    const { handle, label } = tree.rows[index];
    h.send({ type: 'treeAction', id: tree.id, action: 'open', handle, [modifier]: true });
    assert.deepEqual((await next()).selection, [handle]);
    assert.deepEqual(await h.message(), ['open', label, true, 0, label]);
  }
  await h.stop();
});
