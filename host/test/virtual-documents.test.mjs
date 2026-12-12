import assert from 'node:assert/strict';
import { test } from 'node:test';
import { resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const uri = 'snapshot://project/notes.txt?ref%3Dmain#v1';
const fixture = resolve('test/virtual-fixture');
const editor = (id, uri) => ({ id, kind: 'virtual', uri, title: 'notes.txt' });
const empty = { type: 'tabs', active: -1, tabs: [], groups: [{ id: 1, indices: [], active: -1 }] };

test('showTextDocument publishes a provider tab, selection and live text, with no file edits', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const file = { id: 'local', kind: 'text', path: p.path, title: 'local' };
  h.send({ type: 'document', path: p.path, active: true, text: 'source', languageId: 'plaintext', version: 1 });
  h.command('test.virtual');
  const open = await h.next('virtualDocument');
  assert.equal(open.uri, uri);
  assert.equal(open.text, 'Published 😀\nOriginal text');
  assert.equal(open.column, -2);
  assert.equal(open.preview, true);
  h.send({ type: 'tabs', active: 1, tabs: [file, editor('view', uri)], groups: [
    { id: 1, indices: [0], active: 0 }, { id: 2, indices: [1], active: 1, preview: 1 },
  ] });
  const selection = { type: 'virtualSelection', uri, version: 1, anchor: open.anchor, activePosition: open.activePosition };
  h.send(selection);
  h.result(open);
  assert.deepEqual(await h.message(), { shown: uri, selected: '😀', input: uri, column: 2, preview: true });
  h.command('test.virtualEdit');
  assert.deepEqual(await h.message(), { edit: false, save: false });
  h.command('test.virtualChange');
  const refresh = await h.next('virtualDocument');
  assert.equal(refresh.requestId, undefined);
  assert.equal(refresh.text, 'Published 😀\nRevised text');
  assert.equal(refresh.version, 2);
  h.command('test.virtualSelect');
  const change = await h.next('virtualSelection');
  assert.deepEqual(change.anchor, { line: 1, character: 0 });
  assert.equal((await h.next('virtualReveal')).uri, uri);
  h.send({ ...change, version: 2 });
  h.send(selection); // a stale echo must not move the selection back
  h.command('test.inspectSnapshot');
  const result = await h.message();
  assert.equal(result.selected, 'Revised');
  assert.equal(result.active, uri);
  h.send(empty);
  h.command('test.inspectSnapshot');
  assert.equal((await h.message()).documents.includes(uri), false);
  await h.stop();
});

test('vscode.open keeps distinct queries and reuses a live provider model across a diff and a normal tab', async t => {
  const h = await launch(t, project(t), fixture, resolve('test/diff-fixture'));
  h.command('test.virtual');
  const first = await h.next('virtualDocument');
  const a = editor('a', first.uri);
  h.send({ type: 'tabs', active: 0, tabs: [a], groups: [{ id: 1, indices: [0], active: 0 }] });
  h.result(first);
  await h.message();
  h.send({ type: 'command', id: 'test.virtualOpen', args: ['snapshot://project/notes.txt?ref=other#v1', true] });
  const second = await h.next('virtualDocument');
  assert.notEqual(first.uri, second.uri);
  assert.equal(second.title, 'Snapshot');
  assert.equal(second.preserveFocus, true);
  assert.equal(second.preview, false);
  const b = editor('b', second.uri);
  h.send({ type: 'tabs', active: 0, tabs: [a, b], groups: [
    { id: 1, indices: [0], active: 0 }, { id: 2, indices: [1], active: 1 },
  ] });
  h.result(second);
  h.send({ type: 'command', id: 'test.diff', args: [first.uri, '_test_right:/sample.js'] });
  const diff = await h.next('diff');
  h.send({ type: 'tabs', active: 0, tabs: [{ id: 'review', kind: 'diff', title: 'Review', original: diff.original, modified: diff.modified }] });
  h.result(diff);
  h.command('test.inspectSnapshot');
  assert.deepEqual((await h.message()).documents, [first.uri, diff.modified]);
  h.send(empty);
  h.command('test.inspectSnapshot');
  assert.deepEqual((await h.message()).documents, []);
  await h.stop();
});

test('vscode.open can display UTF-8 bytes from a filesystem provider', async t => {
  const h = await launch(t, project(t), fixture, resolve('test/diff-fixture'));
  h.command('test.virtual');
  const first = await h.next('virtualDocument');
  h.send({ type: 'tabs', active: 0, tabs: [editor('a', first.uri)] });
  h.result(first);
  await h.message();
  h.send({ type: 'command', id: 'test.diff', args: [] }); // activate the filesystem extension
  const diff = await h.next('diff');
  h.result(diff);
  h.send({ type: 'command', id: 'test.virtualOpen', args: ['_test_right:/sample.js'] });
  const file = await h.next('virtualDocument');
  assert.equal(file.text, 'line one\nnew text\n');
  h.send({ type: 'tabs', active: 0, tabs: [editor('b', file.uri)] });
  h.result(file);
  h.command('test.inspectSnapshot');
  assert.equal((await h.message()).active, file.uri);
  await h.stop();
});
