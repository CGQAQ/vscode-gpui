import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

async function fixture(t) {
  const info = project(t);
  const root = join(info.dir, 'panels');
  mkdirSync(root);
  writeFileSync(join(root, 'package.json'), JSON.stringify({
    name: 'panels', publisher: 'test', main: './extension.cjs', version: '1.0.0',
    engines: { vscode: '^1.100.0' },
    contributes: { commands: ['panels.open', 'panels.place'].map(command => ({ command, title: command })) },
  }));
  writeFileSync(join(root, 'extension.cjs'), `
    const { window, commands, ViewColumn } = require('vscode');
    let current;
    exports.activate = context => context.subscriptions.push(commands.registerCommand('panels.open', () => {
      for (const title of ['A', 'B']) {
        const panel = window.createWebviewPanel('test', title, ViewColumn.One);
        panel.onDidChangeViewState(() => window.showInformationMessage(JSON.stringify([
          title, panel.visible, panel.active, panel.viewColumn
        ])));
        panel.webview.html = '<main>' + title + '</main>';
        context.subscriptions.push(panel);
      }
    }), commands.registerCommand('panels.place', (action, column, preserveFocus) => {
      const viewColumn = ViewColumn[column];
      if (action === 'reveal') return current.reveal(viewColumn, preserveFocus);
      if (action === 'title') { current.title = 'Renamed'; return; }
      if (action === 'html') { current.webview.html = '<p>Updated</p>'; return; }
      current = window.createWebviewPanel('test', 'Placement', { viewColumn, preserveFocus });
      if (action === 'early') current.reveal(ViewColumn.Two, true);
      if (action !== 'empty') current.webview.html = '<p>First</p>';
      context.subscriptions.push(current);
    }));
  `);
  return launch(t, info, root);
}

test('webview panels distinguish visibility, focus and view columns across two editor groups', async t => {
  const h = await fixture(t);
  h.command('panels.open');
  const { id: a } = await h.next('panel');
  const { id: b } = await h.next('panel');
  const sync = (id, editors, column = 1) => h.send({
    type: 'panelFocus', id, editors, columns: { [a]: 0, [b]: column },
  });
  sync(a, [a, b]);
  assert.deepEqual(await h.message(), ['B', true, false, 2]);
  sync(b, [a, b]);
  assert.deepEqual(await h.message(), ['A', true, false, 1]);
  assert.deepEqual(await h.message(), ['B', true, true, 2]);
  // A normal text editor replaced B in column two. A remains visible.
  sync(null, [a, null]);
  assert.deepEqual(await h.message(), ['B', false, false, 2]);
  // Collapsing the group moves the hidden panel without making it active.
  sync(null, [a], 0);
  assert.deepEqual(await h.message(), ['B', false, false, 1]);
  sync(a, [a], 0);
  assert.deepEqual(await h.message(), ['A', true, true, 1]);
  await h.stop();
});

test('createWebviewPanel and reveal forward placement once, including relative and preserved focus', async t => {
  const h = await fixture(t);
  const run = (...args) => h.send({ type: 'command', id: 'panels.place', args });
  run('open', 'Beside', true);
  const first = await h.next('panel');
  assert.equal(first.column, -2);
  assert.equal(first.preserveFocus, true);
  for (const action of ['title', 'html']) {
    run(action);
    const event = await h.next('panel');
    assert.equal(event.id, first.id);
    assert.equal('column' in event || 'preserveFocus' in event, false);
  }
  const reveal = { type: 'reveal', id: first.id };
  for (const [column, index] of [['One', 0], ['Two', 1], ['Nine', 1], ['Beside', -2]]) {
    run('reveal', column);
    assert.deepEqual(await h.next('reveal'), { ...reveal, column: index, preserveFocus: false });
  }
  run('reveal', 'Active', true);
  assert.deepEqual(await h.next('reveal'), { ...reveal, preserveFocus: true });
  run('reveal');
  assert.deepEqual(await h.next('reveal'), reveal);

  // setImmediate publishes panels without HTML. An immediate reveal before
  // setHtml can also update the pending placement on the same handle.
  run('empty', 'One');
  const empty = await h.next('panel');
  assert.equal(empty.column, 0);
  assert.equal(empty.preserveFocus, false);
  run('early', 'One');
  const early = await h.next('panel');
  assert.equal(early.column, 1);
  assert.equal(early.preserveFocus, true);
  await h.stop();
});
