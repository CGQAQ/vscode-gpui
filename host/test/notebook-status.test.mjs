import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function open(t, index = 1, setup) {
  const p = project(t);
  const h = await launch(t, p, '../examples/notebook-extension', 'test/notebook-status-fixture',
    ...(setup ? [setup(p)] : []));
  const path = join(p.root, 'status.gpnb');
  writeFileSync(path, JSON.stringify({ cells: ['Intro', 'one', 'two'].map((text, i) =>
    ({ language: i ? 'plaintext' : 'markdown', text })) }));
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { id } } = await h.next('notebook');
  const send = (op, args = {}) => h.send({ type: 'notebook', id, op, ...args });
  const cmd = name => h.command('cellStatus.' + name);
  const viewport = (start, end) => send('viewport', { start, end });
  const click = ({ revision, handle, index }, action, extra) =>
    send('statusClick', { revision, handle, index, action, ...extra });
  async function next(predicate = () => true) {
    for (;;) {
      const { event } = await h.next('notebook');
      if (event.op === 'status' && predicate(event)) return event;
    }
  }
  send('focus');
  viewport(index, index + 1);
  const first = await next();
  return { h, send, cmd, viewport, click, next, first };
}

const text = item => item.parts.map(p => p.text ?? p.iconId).join('');

test('visible notebook rows receive sorted actions, original cells and private command arguments', async t => {
  const { h, cmd, click, first, next } = await open(t);
  assert.equal(first.handle, 1);
  assert.deepEqual(first.left.map(text), ['search Inspect', 'v0 one']);
  assert.deepEqual(first.right.map(text), ['Outputs 0', 'Private']);
  assert.equal(first.left[0].tooltip, 'Inspect this cell');
  assert.equal(first.left[1].action, undefined);
  assert.doesNotMatch(JSON.stringify(first), /arguments|cellStatus\.|cacheId/);
  cmd('stats');
  assert.deepEqual(await h.message(), { calls: [1], ranges: [[1, 2]] });
  click(first, 99);
  click(first, first.left[0].action, { handle: 2 });
  click(first, first.left[0].action);
  assert.deepEqual(await h.message(), ['inspect', 1, true]);
  click(first, first.right[1].action);
  assert.deepEqual(await h.message(), ['opaque', true, 1, 0]);
  cmd('refresh');
  const updated = await next();
  assert.equal(text(updated.left[1]), 'v1 one');
  click(first, first.right[1].action);
  click(updated, updated.right[1].action);
  assert.deepEqual(await h.message(), ['opaque', true, 1, 1]);
  await h.stop();
});

test('provider events cancel in-flight work, ignore late results and dispose cached actions', async t => {
  const { h, cmd, click, next } = await open(t);
  cmd('delay');
  assert.deepEqual(await h.message(), ['waiting', 1]);
  cmd('refresh');
  assert.deepEqual(await h.message(), ['cancelled', 1]);
  const latest = await next();
  assert.equal(text(latest.left[1]), 'v1 one');
  cmd('release');
  cmd('wildcard');
  const merged = await next();
  assert.deepEqual(merged.left.map(text), ['search Inspect', 'Any 1', 'v1 one']);
  cmd('dispose');
  assert.deepEqual((await next()).left.map(text), ['Any 1']);
  cmd('removeWildcard');
  const empty = await next();
  assert.deepEqual([empty.left, empty.right], [[], []]);
  click(merged, merged.left[0].action);
  cmd('done');
  assert.equal(await h.message(), 'done');
  await h.stop();
});

test('scrolling, hiding and closing release rows and cancel invisible providers', async t => {
  const { h, cmd, send, click, viewport, first, next } = await open(t);
  viewport(2, 3);
  assert.deepEqual((await next()).left, []);
  const second = await next();
  assert.equal(text(second.left[1]), 'v0 two');
  click(first, first.left[0].action);
  click(second, second.left[0].action);
  assert.deepEqual(await h.message(), ['inspect', 2, true]);
  cmd('delay');
  assert.deepEqual(await h.message(), ['waiting', 2]);
  send('focus', { id: undefined });
  assert.deepEqual(await h.message(), ['cancelled', 2]);
  assert.deepEqual((await next()).left, []);
  send('focus');
  assert.deepEqual(await h.message(), ['waiting', 2]);
  send('close');
  assert.deepEqual(await h.message(), ['cancelled', 2]);
  cmd('release');
  await h.stop();
});

test('cell edits, outputs and row movement refresh just the visible API cells', async t => {
  const { h, send, click, next, first } = await open(t);
  send('text', { handle: 1, text: 'changed' });
  const edited = await next();
  assert.equal(text(edited.left[1]), 'v0 changed');
  send('run', { handle: 1 });
  await next(event => event.right[0] && text(event.right[0]) === 'Outputs 1');
  send('arrange', { order: [1, 2], cells: [] });
  const shifted = await next(event => event.handle === 2 && event.left.length);
  assert.equal(shifted.index, 1);
  click(first, first.left[0].action);
  click(shifted, shifted.left[0].action);
  assert.deepEqual(await h.message(), ['inspect', 1, true]);
  await h.stop();
});

test('activation cannot execute a disposed cell status command', async t => {
  const { h, cmd, click, next } = await open(t, 1, p => {
    writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
      publisher: 'gpui', name: 'lazy-cell-status', version: '1.0.0', engines: { vscode: '^1.90.0' },
      main: './lazy.cjs', contributes: { commands: [{ command: 'lazy.run', title: 'Lazy' }] },
    }));
    writeFileSync(join(p.dir, 'lazy.cjs'), `
      const v = require('vscode');
      exports.activate = async () => {
        v.commands.registerCommand('lazy.run', () => v.window.showInformationMessage('"unexpected"'));
        v.commands.registerCommand('lazy.done', () => v.window.showInformationMessage('"done"'));
        await v.commands.executeCommand('cellStatus.dispose');
      };
    `);
    return p.dir;
  });
  cmd('lazy');
  const row = await next();
  click(row, row.left[0].action);
  assert.deepEqual((await next()).left, []);
  h.command('lazy.done');
  assert.equal(await h.message(), 'done');
  await h.stop();
});

test('workspace edit refreshes status actions after the native splice acknowledgment', async t => {
  const { h, next, first, click } = await open(t, 1, () => 'test/notebook-edit-fixture');
  h.command('test.notebookEdits');
  h.result(await h.next('notebookEdits'), [[{ start: 0, end: 1 }]]);
  assert.equal((await h.message()).applied, true);
  const inserted = await next(row => row.left.length);
  assert.equal(inserted.index, 1);
  assert.notEqual(inserted.handle, first.handle);
  assert.equal(text(inserted.left[1]), 'v0 inserted 😀');
  click(first, first.left[0].action);
  click(inserted, inserted.left[0].action);
  assert.deepEqual(await h.message(), ['inspect', 1, true]);
  await h.stop();
});
