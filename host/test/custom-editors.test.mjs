import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { join, relative, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const extension = resolve('../examples/custom-editors');

async function setup(t, file) {
  const p = project(t);
  const path = join(p.root, file);
  const text = '- [ ] 🍎\r\n- [x] 🚀\r\n';
  writeFileSync(path, text);
  const h = await launch(t, p, extension);
  const doc = { type: 'document', path, languageId: 'plaintext', active: true, dirty: false, text, version: 1 };
  h.send(doc);
  return { path, h, doc };
}

async function panelFor(h, path, binary) {
  const panel = await h.next('panel');
  assert.equal(panel.custom.path, path);
  assert.equal(panel.custom.binary, binary);
  assert.equal(panel.roots.length, 1);
  assert.equal(relative(panel.roots[0], extension), '');
  assert.equal(panel.enableScripts, true);
  assert.match(panel.html, /editor\.js/);
  h.send({ type: 'panelFocus', id: panel.id });
  h.send({ type: 'blur' });
  const post = message => h.send({ type: 'webviewMessage', id: panel.id, message });
  post({ type: 'ready' });
  const data = (await h.next('postMessage')).message;
  return { id: panel.id, post, data, reopen: panel.custom.reopen };
}

test('automatic selector activates a custom text editor over the live document', async t => {
  const { h, path, doc } = await setup(t, 'sample.checklist');
  h.send({ type: 'openEditor', path, auto: true });
  const { id, data, post } = await panelFor(h, path, false);
  assert.equal(data.items[0].label, '🍎');
  post({ type: 'edit', index: 0, version: 1 });
  const edit = await h.next('edit');
  assert.equal(edit.text, doc.text.replace('[ ]', '[x]'));
  h.send({ ...doc, text: edit.text, active: false, dirty: true, version: 2 });
  h.result(edit);
  const change = (await h.next('postMessage')).message;
  assert.ok(change.dirty && change.items[0].checked);
  h.command('workbench.action.files.save');
  const save = await h.next('saveRequest');
  assert.equal(save.path, path);
  h.send({ type: 'save', path });
  h.result(save);
  assert.equal((await h.next('postMessage')).message.dirty, false);
  h.send({ type: 'dispose', id });
  h.send({ type: 'close', path });
  await h.stop();
});

test('priority option contributes to Reopen Editor With and vscode.openWith', async t => {
  const { h, path, doc } = await setup(t, 'sample.md');
  h.send({ type: 'openEditor', path, auto: true });
  h.send({ type: 'openEditor', path, pick: true });
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(item => item.label), ['Checklist', 'Text Editor']);
  h.result(pick, 0);
  const first = await panelFor(h, path, false);
  h.send({ type: 'openEditor', path, pick: true });
  h.result(await h.next('pick'), 1);
  const open = await h.next('open');
  assert.equal(open.path, path);
  h.send({ type: 'dispose', id: first.id });
  h.send(doc);
  h.result(open);
  h.command('sample.tasks.open');
  const second = await panelFor(h, path, false);
  assert.notEqual(second.id, first.id);
  h.send({ type: 'dispose', id: second.id });
  await h.stop();
});

test('binary CustomDocument provider owns undo, redo, saved state and disposal', async t => {
  const p = project(t);
  const path = join(p.root, 'sample.bytegrid');
  writeFileSync(path, Buffer.from([0, 255, 241]));
  const h = await launch(t, p, extension);
  const open = { type: 'openEditor', path, auto: true, readError: 'Binary' };
  h.send(open);
  const { id, data, post } = await panelFor(h, path, true);
  assert.deepEqual(data.bytes, [0, 255, 241]);
  const assertState = async (byte, dirty) => {
    assert.equal((await h.next('customState')).dirty, dirty);
    assert.equal((await h.next('postMessage')).message.bytes[0], byte);
  };
  post({ type: 'edit', index: 0, value: 42 });
  await assertState(42, true);
  const run = action => h.send({ type: 'customAction', id, action });
  run('undo');
  await assertState(0, false);
  run('redo');
  await assertState(42, true);
  run('save');
  assert.equal((await h.next('customState')).dirty, false);
  assert.deepEqual([...readFileSync(path)], [42, 255, 241]);
  run('undo');
  await assertState(0, true);
  post({ type: 'edit', index: 0, value: 11 });
  await assertState(11, true);
  h.send({ type: 'customAction', id, action: 'save', close: true });
  assert.equal((await h.next('customState')).close, true);
  h.send({ type: 'dispose', id });
  const reopen = { group: 1, index: 0, pinned: true, layout: null };
  h.send({ type: 'openEditor', path, viewType: 'sample.hex', reopen });
  const reopened = await panelFor(h, path, true);
  assert.deepEqual(reopened.reopen, reopen);
  assert.notEqual(reopened.id, id);
  assert.equal(reopened.data.bytes[0], 11);
  h.send({ type: 'dispose', id: reopened.id });
  await h.stop();
});
