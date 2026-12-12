import assert from 'node:assert/strict';
import test from 'node:test';
import { join } from 'node:path';
import { writeFileSync } from 'node:fs';
import { project, launch } from './helpers.mjs';

test('tree view activation, expansion, selection, commands, refresh, reveal and disposal', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'local', name: 'tree', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: 'tree.cjs',
    contributes: { views: { explorer: [{ id: 'demo', name: 'Demo' }] } },
  }));
  writeFileSync(join(p.dir, 'tree.cjs'), `
    const v = require('vscode');
    exports.activate = () => {
      const changed = new v.EventEmitter();
      let label = 'Child';
      const tree = v.window.createTreeView('demo', { treeDataProvider: {
        onDidChangeTreeData: changed.event,
        getParent(node) { return node === 2 ? 1 : undefined; },
        getChildren(node) { return node === 1 ? [2] : [1]; },
        getTreeItem(node) {
          const item = new v.TreeItem(node === 1 ? 'Parent' : label, node === 1 ? 1 : 0);
          item.id = String(node);
          if (node === 2) {
            item.command = { command: 'demo.select', title: 'Select', arguments: [node] };
            item.checkboxState = 0;
          }
          return item;
        },
      }});
      v.commands.registerCommand('demo.select', node => {
        label = 'Changed';
        changed.fire(undefined);
        return v.window.showInformationMessage(JSON.stringify([tree.visible, node, tree.selection]));
      });
      v.commands.registerCommand('demo.reveal', () => tree.reveal(2));
      v.commands.registerCommand('demo.close', () => tree.dispose());
    };
  `);
  const h = await launch(t, p, p.dir);
  const next = async filter => {
    for (;;) {
      const event = await h.next('tree');
      if (filter(event)) return event.tree.rows;
    }
  };
  const act = (row, action) => h.send({ type: 'treeAction', id: 'demo', action, handle: row.handle });
  h.command('demo.focus');
  const [root] = await next(e => e.tree.rows.length);
  assert.equal(root.label, 'Parent');
  assert.equal(root.expanded, false);
  act(root, 'toggle');
  const [, child] = await next(e => e.tree.rows.length === 2);
  assert.equal(child.label, 'Child');
  assert.equal(child.depth, 1);
  act(child, 'check');
  await next(e => e.tree.rows[1]?.checked);
  act(child, 'open');
  assert.deepEqual(await h.message(), [true, 2, [2]]);
  await next(e => e.tree.rows[1]?.label === 'Changed');
  act(root, 'toggle');
  await next(e => e.tree.rows.length === 1);
  h.command('demo.reveal');
  const revealed = await next(e => e.reveal === child.handle);
  assert.equal(revealed.length, 2);
  h.command('demo.close');
  assert.equal((await h.next('disposeTree')).id, 'demo');
  await h.stop();
});
