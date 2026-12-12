import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { launch, project } from './helpers.mjs';

const fixture = resolve('test/workspace-save-fixture');
const saveAs = (h, path) => h.send({ type: 'command', id: 'test.workspaceSaveAs', args: [path] });
const saveAll = (h, include) => h.send({ type: 'command', id: 'test.workspaceSaveAll', args: [include] });
const doc = path => ({ type: 'document', path, version: 4, text: 'unsaved', dirty: true, languageId: 'javascript', active: false });

test('workspace.saveAs returns the selected file URI for an inactive document and handles cancel and missing tabs', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const path = join(p.root, 'selected file #1.js');
  h.send(doc(p.path));
  h.send({ ...doc(join(p.root, 'active.js')), active: true });
  saveAs(h, p.path);
  const cancelled = await h.next('saveAsRequest');
  assert.deepEqual(cancelled.target, { kind: 'text', path: p.path, version: 4 });
  h.result(cancelled, null, false);
  assert.equal(await h.message(), null);
  saveAs(h, p.path);
  const chosen = await h.next('saveAsRequest');
  h.send({ type: 'close', path: p.path });
  h.send({ ...doc(path), dirty: false });
  h.send({ type: 'save', path });
  h.result(chosen, { path });
  assert.equal(await h.message(), path);
  saveAs(h, p.path);
  assert.equal(await h.message(), null);
  assert.equal(readFileSync(p.path, 'utf8'), 'source');
  await h.stop();
});

test('saveAll only requests native untitled drafts when explicitly included and reports cancellation', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  h.send(doc(p.path));
  saveAll(h, false);
  const save = await h.next('saveRequest');
  assert.equal(save.path, p.path);
  h.send({ type: 'save', path: p.path });
  h.result(save);
  assert.equal(await h.message(), true);
  h.command('test.workspaceSaveAll');
  assert.equal(await h.message(), true);
  for (const ok of [false, true]) {
    saveAll(h, true);
    const request = await h.next('saveAsRequest');
    assert.deepEqual(request.target, { kind: 'untitled' });
    h.result(request, null, ok);
    assert.equal(await h.message(), ok);
  }
  await h.stop();
});

test('workspace.saveAs waits for serializer and native notebook replacement', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture, resolve('../examples/notebook-extension'));
  const path = join(p.root, 'source.gpnb');
  const destination = join(p.root, 'new.gpnb');
  writeFileSync(path, JSON.stringify({ cells: [{ language: 'plaintext', text: 'source' }] }));
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { id } } = await h.next('notebook');
  h.send({ type: 'notebook', op: 'text', id, handle: 0, text: 'changed' });
  saveAs(h, path);
  const prompt = await h.next('saveAsRequest');
  assert.deepEqual(prompt.target, { kind: 'notebook', path, id, revision: 1 });
  h.result(prompt, { path: destination, action: { id, op: 'saveAs', path: destination, cell: 0 } });
  const opened = await h.next('notebook');
  assert.equal(opened.event.source.id, id);
  assert.equal(opened.event.cells[0].text, 'changed');
  h.result(opened);
  assert.equal(await h.message(), destination);
  assert.equal(JSON.parse(readFileSync(path)).cells[0].text, 'source');
  assert.equal(JSON.parse(readFileSync(destination)).cells[0].text, 'changed');
  await h.stop();
});

test('workspace.saveAs delegates binary files to the provider and waits for custom editor attachment', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture, resolve('../examples/custom-editors'));
  const path = join(p.root, 'source.bytegrid');
  const destination = join(p.root, 'new.bytegrid');
  writeFileSync(path, Buffer.from([0, 255]));
  h.send({ type: 'openEditor', path, auto: true, readError: 'Binary' });
  const { id } = await h.next('panel');
  saveAs(h, path);
  const prompt = await h.next('saveAsRequest');
  assert.deepEqual(prompt.target, { kind: 'binary', path, id, revision: 0 });
  h.result(prompt, { path: destination, action: { id, action: 'saveAs', destination, revision: 0 } });
  const copy = await h.next('panel');
  const handoff = await h.next('customSavedAs');
  assert.equal(handoff.targetId, copy.id);
  h.result(handoff);
  assert.equal(await h.message(), destination);
  assert.deepEqual(readFileSync(destination), readFileSync(path));
  await h.stop();
});

test('virtual Save As preserves the complete provider URI and model identity', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture, resolve('test/virtual-fixture'));
  h.send({ ...doc(p.path), active: true });
  h.command('test.virtual');
  const open = await h.next('virtualDocument');
  const { uri, version, model } = open;
  const tabs = [{ id: 'local', kind: 'text', path: p.path, title: 'local' },
    { id: 'view', kind: 'virtual', uri, title: 'notes.txt' }];
  h.send({ type: 'tabs', active: 1, tabs, groups: [
    { id: 1, indices: [0], active: 0 }, { id: 2, indices: [1], active: 1, preview: 1 },
  ] });
  h.send({ type: 'virtualSelection', uri, version, anchor: open.anchor, activePosition: open.activePosition });
  h.result(open);
  assert.equal((await h.message()).shown, uri);
  saveAs(h, { uri });
  const prompt = await h.next('saveAsRequest');
  assert.deepEqual(prompt.target, { kind: 'virtual', uri, version, model });
  const path = join(p.root, 'copy.txt');
  h.result(prompt, { path });
  assert.equal(await h.message(), path);
  await h.stop();
});

test('Save As waits its turn behind other modal dialogs', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  h.send(doc(p.path));
  h.send({ type: 'command', id: 'test.workspaceSaveQueue', args: [p.path] });
  const modal = await h.next('modalMessage');
  const input = await h.next('pick');
  h.result(input, 'input');
  h.result(modal, 0);
  const save = await h.next('saveAsRequest');
  assert.ok(save.requestId > input.requestId);
  h.result(save, null, false);
  assert.deepEqual(await h.message(), ['Continue', null, 'input']);
  await h.stop();
});
