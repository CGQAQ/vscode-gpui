import assert from 'node:assert/strict';
import test from 'node:test';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileUri, launch, project } from './helpers.mjs';

async function setup(t) {
  const p = project(t);
  const h = await launch(t, p, '../examples/notebook-extension', 'test/notebook-create-fixture');
  const run = (op, index = 0) => h.send({ type: 'command', id: 'test.createNotebook', args: [op, index] });
  const snapshot = ({ id, path, untitledUri: uri, viewType, title }) => h.send({ type: 'tabs', active: 0, tabs: [
    { id: 'notebook:' + id, notebookId: id, kind: 'notebook', title: title || path, path, uri, viewType },
  ] });
  const answer = async () => {
    const opened = await h.next('notebook');
    h.result(opened);
    return opened.event;
  };
  const show = async () => {
    const opened = await h.next('notebook');
    snapshot(opened.event);
    h.result(opened);
    return opened.event;
  };
  const destination = join(p.root, 'saved.gpnb');
  const choose = (prompt, id) => h.result(prompt, { path: destination, action: { id, op: 'saveAs', path: destination, cell: 0 } });
  const close = id => h.send({ type: 'notebook', op: 'close', id });
  return { h, run, answer, show, close, snapshot, choose, destination };
}

test('new and explicitly empty notebooks have unique identities, hidden edits survive first display', async t => {
  const { h, run, answer, snapshot, close } = await setup(t);
  run('create');
  const first = await h.message();
  assert.equal(first.uri, 'untitled:Untitled-1.gpnb?gpui.text-notebook');
  assert.equal(first.dirty, false);
  assert.ok(first.untitled && first.same && !first.active && !first.count);
  run('empty');
  const second = await h.message();
  assert.notEqual(second.uri, first.uri);
  assert.equal(second.dirty, true);
  assert.equal(second.count, 0);
  // A notebook with changes opens behind the others.
  const behind = await answer();
  assert.equal(behind.untitledUri, second.uri);
  assert.ok(behind.background && behind.preserveFocus);
  run('insert');
  const edited = await h.message();
  assert.equal(edited.text, 'inserted');
  assert.equal(edited.dirty, true);
  const book = await answer();
  run('show');
  const reveal = await h.next('notebook');
  assert.equal(reveal.event.id, book.id);
  snapshot(book);
  h.result(reveal);
  assert.equal(book.untitledUri, first.uri);
  assert.equal(book.dirty, true);
  assert.equal(book.revision, 1);
  assert.equal(book.cells[0].text, 'inserted');
  const shown = await h.message();
  assert.equal(shown.tab, first.uri);
  assert.ok(shown.active);
  close(book.id);
  run('closeInfo');
  const closed = await h.message();
  assert.equal(closed.isClosed, true);
  assert.deepEqual(closed.loaded, [second.uri]);
  run('stale');
  assert.match(await h.message(), /closed/);
  run('badType');
  assert.match(await h.message(), /Unknown notebook type/);
  await h.stop();
});

test('populated draft carries output bytes, kernel updates and metadata through cancelled then successful save', async t => {
  const { h, run, show, snapshot, close, choose, destination } = await setup(t);
  run('populate');
  const book = await show();
  const state = await h.message();
  assert.equal(state.tab, state.uri);
  assert.deepEqual(state.changes, [{ uri: state.uri, dirty: true, added: ['hello'] }]);
  assert.ok(state.same && state.dirty && state.untitled && state.active);
  assert.equal(book.path, undefined);
  assert.equal(book.title, 'Untitled-1.gpnb');
  assert.equal(book.cells[0].output, 'hello result');
  assert.deepEqual(state.bytes, [0, 1, 255]);
  assert.deepEqual(state.metadata, { label: 'notebook metadata' });
  assert.deepEqual(state.cellMetadata, { label: 'cell metadata' });
  assert.match(state.cellUri, /^vscode-notebook-cell:Untitled-1\.gpnb\?gpui\.text-notebook#/);
  run('save');
  const prompt = await h.next('saveAsRequest');
  assert.deepEqual(prompt.target, { kind: 'notebook', id: book.id, revision: 0 });
  h.result(prompt, null, false);
  assert.equal(await h.message(), false);
  assert.ok(!existsSync(destination));
  h.send({ type: 'notebook', op: 'run', id: book.id, handle: 0 });
  for (;;) {
    const { event } = await h.next('notebook');
    if (!event.running && event.success) {
      assert.match(event.output, /HELLO/);
      break;
    }
  }
  run('save');
  choose(await h.next('saveAsRequest'), book.id);
  const replacement = await h.next('notebook');
  const saved = replacement.event;
  assert.equal(saved.path, destination);
  assert.equal(saved.source.id, book.id);
  assert.equal(saved.source.unchanged, true);
  assert.equal(saved.dirty, false);
  close(book.id);
  snapshot(saved);
  h.result(replacement);
  assert.equal(await h.message(), true);
  run('closeInfo');
  const info = await h.message();
  assert.deepEqual(info.closed, [state.uri]);
  assert.deepEqual(info.saved, [fileUri(destination)]);
  assert.deepEqual(info.loaded, [fileUri(destination)]);
  assert.deepEqual(JSON.parse(readFileSync(destination)).metadata, state.metadata);
  await h.stop();
});

test('workspace save routes untitled notebooks through Save As and refuses a stale draft revision', async t => {
  const { h, run, show, choose, destination } = await setup(t);
  run('hidden');
  const state = await h.message();
  run('skipUntitled');
  assert.equal(await h.message(), true);
  run('workspaceSave');
  const book = await show();
  assert.equal(book.untitledUri, state.uri);
  const prompt = await h.next('saveAsRequest');
  h.send({ type: 'notebook', op: 'text', id: book.id, handle: 0, text: 'newer' });
  choose(prompt, book.id);
  const failed = await h.next('notebook');
  assert.equal(failed.event.op, 'failed');
  assert.equal(await h.message(), false);
  assert.ok(!existsSync(destination));
  run('workspaceSaveAs');
  choose(await h.next('saveAsRequest'), book.id);
  const saved = await show();
  assert.equal(saved.cells[0].text, 'newer');
  assert.equal(await h.message(), destination);
  await h.stop();
});

test('native New Notebook opens a clean editor and Save All can cancel an untitled draft', async t => {
  const { h, run, close } = await setup(t);
  h.send({ type: 'notebook', op: 'new' });
  const { event } = await h.next('notebook');
  assert.equal(event.op, 'opened');
  assert.equal(event.dirty, false);
  assert.deepEqual(event.cells, []);
  h.send({ type: 'notebook', op: 'arrange', id: event.id, order: [0],
    cells: [{ handle: 0, language: 'plaintext', markup: false, text: 'new' }] });
  run('saveAll');
  const prompt = await h.next('saveAsRequest');
  assert.equal(prompt.target.id, event.id);
  h.result(prompt, null, false);
  assert.equal(await h.message(), false);
  close(event.id);
  await h.stop();
});
