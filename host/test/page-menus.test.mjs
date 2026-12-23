import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const clipboard = ['Cut', 'Copy', 'Paste'];

async function fixture(t, menus) {
  const info = project(t);
  const root = join(info.dir, 'pages');
  mkdirSync(root);
  const commands = ['open', 'create', 'rename', 'missing'].map(name => ({ command: 'pages.' + name, title: name }));
  commands[2].enablement = 'pages.ready';
  writeFileSync(join(root, 'package.json'), JSON.stringify({
    name: 'pages', publisher: 'test', main: './extension.cjs', version: '1.0.0', engines: { vscode: '^1.100.0' },
    contributes: {
      commands, submenus: [{ id: 'pages.more', label: 'More' }],
      menus: { 'webview/context': menus, 'pages.more': [{ command: 'pages.missing' }] },
    },
  }));
  writeFileSync(join(root, 'extension.cjs'), `
    const { window, commands, ViewColumn } = require('vscode');
    exports.activate = context => {
      for (const name of ['create', 'rename']) context.subscriptions.push(commands.registerCommand('pages.' + name, (...args) => {
        commands.executeCommand('setContext', 'pages.ready', true);
        return window.showInformationMessage(JSON.stringify([name, args]));
      }));
      context.subscriptions.push(commands.registerCommand('pages.open', () => {
        const panel = window.createWebviewPanel('cats', 'Cats', ViewColumn.One, { enableScripts: true });
        panel.webview.html = '<main>Cats</main>';
        context.subscriptions.push(panel);
      }));
    };
  `);
  const h = await launch(t, info, root);
  h.command('pages.open');
  const { id: panel } = await h.next('panel');
  let id = 0;
  const open = async (context, from = panel) => {
    h.send({ type: 'pageMenu', id: ++id, panel: from, context });
    const menu = await h.next('pageMenu');
    assert.equal(menu.id, id);
    return menu.items;
  };
  const run = (command, menu = id) => h.send({ type: 'pageCommand', id: menu, command });
  return { h, open, run, panel };
}

test('elements of a page choose the entries of its menu, and commands get what they say', async t => {
  const { h, open, run, panel } = await fixture(t, [
    { command: 'pages.create', when: "webviewId == 'cats' && webviewSection == 'editor'" },
    { command: 'pages.rename', when: "webviewId == 'cats' && webviewSection == 'editor'", group: 'navigation@2' },
    { submenu: 'pages.more', when: "webviewId == 'cats' && webviewSection == 'editor'", group: '1_more' },
    { command: 'pages.create', when: "webviewId == 'dogs'" },
  ]);
  assert.deepEqual((await open({})).map(item => item.title), clipboard);
  const context = { webviewSection: 'editor', mouseCount: 4 };
  const items = await open(context);
  assert.deepEqual(items.map(item => item.title), ['rename', 'More', ...clipboard, 'create']);
  assert.deepEqual(items.map(item => item.group), ['navigation', '1_more', ...Array(3).fill('5_cutcopypaste'), '']);
  assert.deepEqual(items.map(item => !!item.enabled), [false, false, true, true, true, true]);
  assert.deepEqual(items[1].children.map(item => item.id), ['pages.missing']);
  // An entry that is disabled or not in the menu does nothing.
  run('pages.rename');
  run('pages.open');
  run('pages.create');
  assert.deepEqual(await h.message(), ['create', [{ ...context, webview: 'cats' }]]);
  let menus;
  do { menus = await h.next('menus'); } while (!menus.palette['pages.rename']);
  assert.ok((await open(context))[0].enabled);
  run('pages.rename');
  assert.equal((await h.message())[0], 'rename');
  // Another menu or a closed page takes the entries away.
  const only = await open({ ...context, preventDefaultContextMenuItems: true });
  assert.deepEqual(only.map(item => item.title), ['rename', 'More', 'create']);
  run('pages.create', 2);
  h.send({ type: 'dispose', id: panel });
  run('pages.create');
  assert.deepEqual(await open(context), []);
  h.send({ type: 'command', id: 'pages.create', args: ['last'] });
  assert.deepEqual(await h.message(), ['create', ['last']]);
  await h.stop();
});

test('without contributed menus a page has the entries of the clipboard', async t => {
  const { h, open } = await fixture(t, []);
  assert.deepEqual((await open({ webviewId: 'other' })).map(item => item.id), ['editor.action.clipboardCutAction',
    'editor.action.clipboardCopyAction', 'editor.action.clipboardPasteAction']);
  assert.deepEqual(await open({ preventDefaultContextMenuItems: true }), []);
  assert.equal((await open({ preventDefaultContextMenuItems: false })).length, 3);
  await h.stop();
});
