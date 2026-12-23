import assert from 'node:assert/strict';
import test from 'node:test';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { launch, project } from './helpers.mjs';

async function open(t, size = 4, ...extensions) {
  const p = project(t);
  const h = await launch(t, p, '../examples/notebook-extension', 'test/notebook-cell-fixture', ...extensions);
  await h.next('menus');
  const path = join(p.root, 'cells.gpnb');
  writeFileSync(path, JSON.stringify({ cells: Array.from({ length: size }, (_, i) =>
    ({ language: i ? 'plaintext' : 'markdown', text: 'cell' + i })) }));
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { id } } = await h.next('notebook');
  const send = (op, args = {}) => h.send({ type: 'notebook', id, op, ...args });
  send('focus');
  const menu = (await h.next('menus')).notebook;
  const click = (name, index, { token } = menu, handle = index) =>
    h.send({ type: 'notebookCellCommand', id, token, handle, index, command: 'cells.' + name });
  async function until(predicate) {
    for (;;) {
      const { notebook } = await h.next('menus');
      if (predicate(notebook)) return notebook;
    }
  }
  return { h, menu, send, click, until };
}

function items({ cells }, index) {
  return cells.tables[cells.rows[index][1]];
}

const focused = (menu, i) => items(menu, i).at(-1).children.find(entry => entry.id === 'cells.focused').enabled;

test('cell actions restore the exact clicked NotebookCell without changing focus', async t => {
  const { h, menu, send, click, until } = await open(t);
  assert.deepEqual(menu.items, []);
  assert.equal(menu.cells.tables.length, 2);
  assert.deepEqual(items(menu, 0).map(e => e.id ?? e.title), ['cells.markup', 'Cell Tools']);
  const code = items(menu, 2)[0];
  assert.equal(code.id, 'cells.code');
  assert.equal(code.iconId, 'code');
  assert.equal(focused(menu, 0), 1);
  assert.equal(focused(menu, 1), 0);
  click('inactive', 0);
  click('code', 0);
  click('focused', 2);
  click('code', 2, menu, 1);
  click('code', 2);
  assert.deepEqual(await h.message(), ['code', 2, 'cell2', true, 0]);
  click('markup', 0);
  assert.deepEqual(await h.message(), ['markup', 0, 'cell0', true, 0]);
  send('select', { index: 1 });
  const selected = await until(n => focused(n, 1));
  assert.equal(focused(selected, 0), 0);
  assert.equal(selected.cells.tables.length, 3);
  click('focused', 0);
  click('focused', 1, selected);
  assert.deepEqual(await h.message(), ['focused', 1, 'cell1', true, 1]);
  click('hide', 1, selected);
  const hidden = await until(n => items(n, 1).length === 1);
  click('focused', 1, selected);
  click('focused', 1, hidden);
  click('code', 1, hidden);
  assert.deepEqual(await h.message(), ['code', 1, 'cell1', true, 1]);
  await h.stop();
});

test('execution state and output menus follow the target even for a non-focused row', async t => {
  const { h, send, click, until } = await open(t);
  const output = (menu, i) => items(menu, i).at(-1).children.some(entry => entry.id === 'cells.outputs');
  send('run', { handle: 2 });
  const running = await until(n => !items(n, 2)[0].enabled);
  assert.equal(items(running, 1)[0].enabled, 1);
  const finished = await until(n => output(n, 2));
  assert.ok(!output(finished, 1));
  click('outputs', 1, finished);
  click('outputs', 2, finished);
  assert.deepEqual(await h.message(), ['outputs', 2, 'cell2', true, 0]);
  send('run', { handle: 3 });
  const next = await until(n => output(n, 3));
  assert.ok(output(next, 2));
  click('outputs', 3, next);
  assert.deepEqual(await h.message(), ['outputs', 3, 'cell3', true, 0]);
  await h.stop();
});

test('cell commands reject removed handles and stale positions after a splice', async t => {
  const { h, menu, send, click, until } = await open(t);
  send('arrange', { order: [0, 2, 3], cells: [] });
  const removed = await until(n => n.cells.rows.length === 3);
  assert.deepEqual(removed.cells.rows.map(r => r[0]), [0, 2, 3]);
  send('arrange', { order: [0, 2, 4, 3], cells: [{ handle: 4, language: 'plaintext', markup: false, text: '' }] });
  const inserted = await until(n => n.cells.rows.length === 4);
  click('code', 1, menu);
  click('code', 1, inserted);
  click('code', 2, inserted, 2);
  click('code', 1, inserted, 2);
  assert.deepEqual(await h.message(), ['code', 1, 'cell2', true, 0]);
  await h.stop();
});

test('large notebooks transmit one action table per distinct result', async t => {
  const { h, menu } = await open(t, 2048);
  assert.equal(menu.cells.rows.length, 2048);
  assert.equal(menu.cells.tables.length, 2);
  assert.ok(JSON.stringify(menu.cells).length < 32 * 1024);
  await h.stop();
});

test('batched execution coalesces row updates and preserves the last state', async t => {
  const count = 64;
  const { h, send, until } = await open(t, count + 1, 'test/notebook-edit-fixture');
  h.send({ type: 'command', id: 'test.notebookSelections', args: ['kernel'] });
  await h.message();
  const handles = Array.from({ length: count }, (_, i) => i + 1);
  send('run', { handles });
  const pick = await h.next('pick');
  h.result(pick, pick.items.find(i => i.label === 'Inspect Batch').handle);
  assert.deepEqual((await h.message()).executed, handles);
  let snapshots = 0;
  const running = await until(menu => {
    snapshots++;
    return !items(menu, count)[0].enabled;
  });
  assert.ok(snapshots < count, 'expected fewer updates than cells, saw ' + snapshots);
  assert.equal(running.cells.tables.length, 2);
  send('cancel', { handles });
  const stopped = await until(menu => handles.every(i => items(menu, i)[0].enabled));
  assert.equal(stopped.cells.tables.length, 2);
  await h.stop();
});

test('lazy activation rechecks the cell menu and handles a cell-specific URI expression', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'gpui', name: 'lazy-cell', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: 'action.cjs',
    contributes: {
      commands: [{ command: 'lazy.run', title: 'Run' }],
      menus: { 'notebook/cell/title': [{ command: 'lazy.run', when: 'notebookCellResource =~ /^vscode-notebook-cell:/ && !lazy.hidden' }] },
    },
  }));
  writeFileSync(join(p.dir, 'action.cjs'), `
    const v = require('vscode');
    exports.activate = async () => {
      v.commands.registerCommand('lazy.run', () => v.window.showInformationMessage('"unexpected"'));
      v.commands.registerCommand('lazy.done', () => v.window.showInformationMessage('"done"'));
      await v.commands.executeCommand('setContext', 'lazy.hidden', true);
    };`);
  const h = await launch(t, p, '../examples/notebook-extension', p.dir);
  await h.next('menus');
  const path = join(p.root, 'lazy.gpnb');
  writeFileSync(path, JSON.stringify({ cells: [0, 1].map(i => ({ language: 'plaintext', text: String(i) })) }));
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { id } } = await h.next('notebook');
  h.send({ type: 'notebook', id, op: 'focus' });
  const { notebook } = await h.next('menus');
  assert.equal(notebook.cells.tables.length, 1);
  assert.equal(items(notebook, 1)[0].id, 'lazy.run');
  h.send({ type: 'notebookCellCommand', id, token: notebook.token, index: 1, handle: 1, command: 'lazy.run' });
  assert.deepEqual(items((await h.next('menus')).notebook, 1), []);
  h.command('lazy.done');
  assert.equal(await h.message(), 'done');
  await h.stop();
});
