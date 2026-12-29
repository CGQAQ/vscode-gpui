import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

const extension = resolve('test/boards-fixture');

async function setup(t, files) {
  const p = project(t);
  for (const [name, bytes] of Object.entries(files)) writeFileSync(join(p.root, name), Buffer.from(bytes));
  const h = await launch(t, p, extension);
  const command = (id, ...args) => h.send({ type: 'command', id, args });
  // The page as the window shows it: it tells that it is ready, and gets its contents.
  async function page() {
    const panel = await h.next('panel');
    h.send({ type: 'panelFocus', id: panel.id });
    h.send({ type: 'webviewMessage', id: panel.id, message: 'ready' });
    return panel;
  }
  return { h, root: p.root, command, page };
}

const open = (h, path, viewType, more) => h.send({ type: 'openEditor', path, viewType, ...more });

test('two pages show one document of an extension', async t => {
  const { h, root, command, page } = await setup(t, { 'a.paint': [1, 2] });
  const path = join(root, 'a.paint');
  open(h, path, 'boards.paint');
  const first = await page();
  assert.equal(first.custom.single, false);
  open(h, path, 'boards.paint', { options: [1] });
  h.result(await h.next('customPlace'), null);
  const second = await page();
  assert.notEqual(second.id, first.id);
  assert.equal(second.column, 1);
  // Both hear of the change, and the first one can close with it.
  command('boards.add');
  const states = [await h.next('customState'), await h.next('customState')];
  assert.deepEqual(states.map(({ id, dirty, close }) => [id, dirty, close]), [[first.id, true, false], [second.id, true, false]]);
  h.send({ type: 'dispose', id: first.id });
  h.send({ type: 'customAction', id: second.id, action: 'save', close: true });
  const saved = await h.next('customState');
  assert.deepEqual([saved.id, saved.dirty, saved.close], [second.id, false, true]);
  assert.deepEqual([...readFileSync(path)], [1, 2, 3]);
  await h.stop();
});

test('an extension that can show a document only once keeps its page', async t => {
  const { h, root, page } = await setup(t, { 'a.single': [1] });
  const path = join(root, 'a.single');
  open(h, path, 'boards.single');
  const { id, custom } = await page();
  assert.equal(custom.single, true);
  open(h, path, 'boards.single', { options: [1] });
  assert.deepEqual(await h.next('reveal'), { type: 'reveal', id, column: 1, preserveFocus: false });
  await h.stop();
});

test('a new document gets its place when it is saved', async t => {
  const { h, root, command, page } = await setup(t, {});
  const path = join(root, 'new.paint');
  command('boards.new', path);
  const draft = await page();
  assert.match(draft.custom.path, /^untitled:\/.*\/new\.paint$/);
  assert.deepEqual([draft.title, draft.custom.dirty], ['new.paint', false]);
  command('boards.add');
  assert.equal((await h.next('customState')).dirty, true);
  command('workbench.action.files.save');
  const ask = await h.next('saveAsRequest');
  assert.deepEqual([ask.target.kind, ask.target.path, ask.target.id], ['binary', draft.custom.path, draft.id]);
  const action = { type: 'customAction', id: draft.id, action: 'saveAs', revision: ask.target.revision, destination: path, overwrite: false };
  h.result(ask, { path, action });
  const file = await page();
  assert.equal(file.custom.path, path);
  const swap = await h.next('customSavedAs');
  assert.deepEqual([swap.id, swap.targetId], [draft.id, file.id]);
  h.result(swap);
  const state = await h.next('customState');
  assert.deepEqual([state.id, state.dirty, state.savedAs], [draft.id, false, file.id]);
  assert.deepEqual([...readFileSync(path)], [7, 2]);
  await h.stop();
});

test('closing a new document writes it without opening it again', async t => {
  const { h, root, command, page } = await setup(t, {});
  const path = join(root, 'other.paint');
  command('boards.new', join(root, 'new.paint'));
  const panel = await page(), { id } = panel;
  h.showPage(panel);
  command('boards.add');
  const { revision } = await h.next('customState');
  h.send({ type: 'customAction', id, action: 'saveAs', revision, destination: path, overwrite: false, close: true });
  const state = await h.next('customState');
  assert.deepEqual([state.id, state.dirty, state.close], [id, false, true]);
  assert.deepEqual([...readFileSync(path)], [7, 2]);
  await h.stop();
});

test('an editor of an extension shows files of its file system', async t => {
  const { h, command, page } = await setup(t, {});
  command('boards.far');
  const panel = await page(), { id, custom, title } = panel;
  h.showPage(panel);
  assert.deepEqual([custom.path, title], ['memo:/far.paint', 'far.paint']);
  command('boards.add');
  assert.equal((await h.next('customState')).dirty, true);
  h.send({ type: 'customAction', id, action: 'save' });
  assert.equal((await h.next('customState')).dirty, false);
  await h.stop();
});
