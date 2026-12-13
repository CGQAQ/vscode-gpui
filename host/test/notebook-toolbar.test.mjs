import assert from 'node:assert/strict';
import test from 'node:test';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { launch, project } from './helpers.mjs';

async function open(t) {
  const p = project(t);
  const h = await launch(t, p, '../examples/notebook-extension', 'test/notebook-toolbar-fixture');
  const first = await h.next('menus');
  assert.equal(first.notebook, undefined);
  assert.equal(first.palette['nb.inspect'], 0);
  const path = join(p.root, 'notebook toolbar.gpnb');
  writeFileSync(path, JSON.stringify({ cells: [
    { language: 'markdown', text: '# Document' }, { language: 'plaintext', text: 'hello' },
  ] }));
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { id } } = await h.next('notebook');
  const send = (op, args = {}) => h.send({ type: 'notebook', id, op, ...args });
  send('focus');
  const menu = await h.next('menus');
  assert.equal(menu.palette['nb.inspect'], 0xffffffff);
  const { notebook } = menu;
  assert.equal(notebook.id, id);
  const click = (name, { token } = notebook, target = id) =>
    h.send({ type: 'notebookToolbarCommand', id: target, token, command: 'nb.' + name });
  async function until(predicate) {
    for (;;) {
      const { notebook } = await h.next('menus');
      if (predicate(notebook)) return notebook;
    }
  }
  return { h, notebook, send, click, until };
}

test('notebook toolbar uses active resource, selection, localized action metadata and serialized toolbar context', async t => {
  const { h, notebook, send, click, until } = await open(t);
  assert.deepEqual(notebook.items.map(e => e.id ?? e.title), ['nb.cell', 'nb.inspect', 'nb.status', 'Notebook Tools']);
  const [cell, inspect, status, tools] = notebook.items;
  assert.equal(cell.enabled, 0);
  assert.equal(inspect.iconId, 'search');
  assert.equal(inspect.title, 'Inspect');
  assert.equal(status.group, 'status');
  assert.deepEqual(tools.children.map(e => e.id), ['nb.hide']);
  click('cell');
  click('wrong');
  click('status', notebook, 'another-editor');
  click('output');
  click('inspect');
  assert.deepEqual(await h.message(), ['inspect', 'notebookToolbar', true, true, 0]);
  send('select', { index: 1 });
  const code = await until(n => n.items[0].enabled);
  assert.notEqual(code.token, notebook.token);
  click('status');
  click('cell', code);
  assert.deepEqual(await h.message(), ['cell', 'notebookToolbar', true, true, 1]);
  send('run', { handle: 1 });
  await until(n => !n.items[0].enabled);
  const result = await until(n => n.items.at(-1).children?.some(item => item.id === 'nb.output'));
  click('output', result);
  assert.deepEqual(await h.message(), ['output', 'notebookToolbar', true, true, 1]);
  send('save');
  const saved = await until(n => !n.items.at(-1).children.some(item => item.id === 'nb.output'));
  click('output', result);
  click('status', saved);
  assert.deepEqual(await h.message(), ['status', 'notebookToolbar', true, true, 1]);
  await h.stop();
});

test('stale notebook callbacks are dropped on setContext, blur and close', async t => {
  const { h, notebook, send, click, until } = await open(t);
  click('hide');
  const hidden = await until(n => !n.items.some(item => item.id === 'nb.inspect'));
  assert.deepEqual(hidden.items.map(i => i.id), ['nb.cell', 'nb.status']);
  click('inspect');
  click('inspect', hidden);
  send('focus', { id: undefined });
  const blurred = await h.next('menus');
  assert.equal(blurred.notebook, undefined);
  assert.equal(blurred.palette['nb.inspect'], 0);
  click('status', hidden);
  send('focus');
  const refocused = await until(n => n);
  assert.notEqual(refocused.token, hidden.token);
  click('status', hidden);
  click('status', refocused);
  assert.deepEqual(await h.message(), ['status', 'notebookToolbar', true, true, 0]);
  send('close');
  assert.equal((await h.next('menus')).notebook, undefined);
  click('status', notebook);
  await h.stop();
});

test('group changes invalidate notebook menus even while both notebooks stay visible', async t => {
  const p = project(t);
  const h = await launch(t, p, '../examples/notebook-extension', 'test/notebook-toolbar-fixture');
  await h.next('menus');
  const tabs = [];
  for (const title of ['a.gpnb', 'b.gpnb']) {
    const path = join(p.root, title);
    writeFileSync(path, JSON.stringify({ cells: [{ language: 'plaintext', text: title }] }));
    h.send({ type: 'notebook', op: 'open', path });
    const { event: { id, viewType } } = await h.next('notebook');
    tabs.push({ kind: 'notebook', title, path, viewType, id: title, notebookId: id });
  }
  const focus = async active => {
    h.send({ type: 'tabs', active, tabs, groups: [
      { id: 1, active: 0, indices: [0] }, { id: 2, active: 1, indices: [1] },
    ] });
    return (await h.next('menus')).notebook;
  };
  const a = await focus(0);
  const b = await focus(1);
  assert.equal(a.id, tabs[0].notebookId);
  assert.equal(b.id, tabs[1].notebookId);
  h.send({ type: 'notebookToolbarCommand', id: a.id, token: a.token, command: 'nb.inspect' });
  h.send({ type: 'notebookToolbarCommand', id: b.id, token: b.token, command: 'nb.status' });
  assert.deepEqual(await h.message(), ['status', 'notebookToolbar', true, true, 0]);
  await h.stop();
});

test('lazy activation can invalidate the requested notebook command', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'gpui', name: 'lazy-notebook', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: 'action.cjs',
    contributes: {
      commands: [{ command: 'lazy.run', title: 'Run' }],
      menus: { 'notebook/toolbar': [{ command: 'lazy.run', when: '!lazy.hidden' }] },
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
  writeFileSync(path, JSON.stringify({ cells: [] }));
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { id } } = await h.next('notebook');
  h.send({ type: 'notebook', id, op: 'focus' });
  const { notebook } = await h.next('menus');
  assert.equal(notebook.items[0].id, 'lazy.run');
  h.send({ type: 'notebookToolbarCommand', id, token: notebook.token, command: 'lazy.run' });
  assert.deepEqual((await h.next('menus')).notebook.items, []);
  h.command('lazy.done');
  assert.equal(await h.message(), 'done');
  await h.stop();
});
