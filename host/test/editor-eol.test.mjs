import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { resolve, join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function setup(t, text, crlf) {
  const p = project(t);
  const h = await launch(t, p, resolve('test/editor-eol-fixture'));
  const doc = { type: 'document', path: p.path, version: 3, active: true, text, crlf, languageId: 'plaintext', dirty: false };
  const ask = (...args) => h.send({ type: 'command', id: 'test.eol', args });
  h.send(doc);
  return { p, h, doc, ask };
}

test('single-line editor EOL survives metadata-only edits and subsequent insertion', async t => {
  const { h, doc, ask } = await setup(t, '😀a', false);
  ask('editor', 2);
  const edit = await h.next('edit');
  assert.equal(edit.version, 3);
  assert.equal(edit.crlf, true);
  assert.equal(edit.text, doc.text);
  h.send({ ...doc, crlf: true, dirty: true, version: 4 });
  h.result(edit);
  assert.deepEqual(await h.message(), {
    ok: true, version: 4, eol: 2, text: '😀a', dirty: true, events: [[2, 4, [[0, 3, '😀a']]]],
  });
  ask('editor', 2);
  assert.deepEqual((await h.message()).events, []);
  ask('insert', '\nb');
  const insert = await h.next('edit');
  assert.equal(insert.text, '😀a\r\nb');
  assert.equal(insert.crlf, undefined);
  h.send({ ...doc, text: insert.text, crlf: true, version: 5, dirty: true });
  h.result(insert);
  assert.equal((await h.message()).eol, 2);
  ask('editor', 1, '\r\nc');
  const both = await h.next('edit');
  assert.equal(both.text, '😀a\nb\nc');
  assert.equal(both.crlf, false);
  h.send({ ...doc, text: both.text, crlf: false, version: 6, dirty: true });
  h.result(both);
  assert.deepEqual((await h.message()).events, [[1, 6, [[0, 6, '😀a\nb\nc']]]]);
  await h.stop();
});

test('WorkspaceEdit EOL carries explicit LF for open and closed files and rejects stale changes', async t => {
  const { p, h, doc, ask } = await setup(t, 'single', true);
  const other = join(p.root, 'other.txt');
  writeFileSync(other, 'one\r\ntwo');
  ask('workspace', 1, other);
  const batch = await h.next('workspaceEdit');
  assert.deepEqual(batch.changes.map(c => [c.path, c.version, c.crlf, c.text]), [
    [doc.path, 3, false, 'single'], [other, undefined, false, 'one\ntwo'],
  ]);
  assert.equal(batch.changes[1].original, 'one\r\ntwo');
  h.result(batch, null, false);
  assert.deepEqual(await h.message(), {
    ok: false, version: 3, eol: 2, text: 'single', dirty: false, events: [],
  });
  ask('workspace', 1);
  const edit = await h.next('edit');
  assert.equal(edit.crlf, false);
  h.send({ ...doc, version: 4, dirty: true, crlf: false });
  h.result(edit);
  assert.equal((await h.message()).eol, 1);
  await h.stop();
});

test('the EOL command waits for the native picker and refreshed snapshot', async t => {
  const { h, doc, ask } = await setup(t, 'a\nb', false);
  ask('picker');
  const event = await h.next('changeEol');
  assert.equal(event.path, doc.path);
  assert.equal(event.version, doc.version);
  h.send({ ...doc, version: 4, dirty: true, crlf: true, text: 'a\r\nb' });
  h.result(event);
  assert.deepEqual(await h.message(), {
    ok: true, version: 4, eol: 2, text: 'a\r\nb', dirty: true, events: [[2, 4, [[0, 3, 'a\r\nb']]]],
  });
  await h.stop();
});

test('writable provider keeps the selected EOL and saves its original UTF-16 encoding', async t => {
  const h = await launch(t, project(t), resolve('test/virtual-fixture'), resolve('test/editor-eol-fixture'));
  h.command('test.openScratch');
  const open = await h.next('virtualDocument');
  const { uri, model } = open;
  assert.equal(open.crlf, true);
  h.send({ type: 'tabs', active: 0, tabs: [{ id: 'scratch', kind: 'virtual', uri, title: 'notes.txt' }] });
  h.result(open);
  const ask = (...args) => h.send({ type: 'command', id: 'test.eol', args });
  ask('editor', 1);
  const edit = await h.next('workspaceEdit');
  const text = 'Hello 😀\nWorld';
  assert.deepEqual(edit.virtualChanges, [{ uri, model, version: 1, crlf: false, text, spans: [] }]);
  h.send({ type: 'virtualChanged', uri, model, version: 2, crlf: false, text, dirty: true });
  h.result(edit);
  assert.equal((await h.message()).eol, 1);
  h.send({ type: 'virtualWrite', uri, model, version: 2, session: 12 });
  assert.equal((await h.next('virtualWritten')).error, undefined);
  h.command('test.scratchInfo');
  const stored = await h.message();
  assert.equal(stored.hex, Buffer.from('\uFEFF' + text, 'utf16le').swap16().toString('hex'));
  assert.equal(stored.dirty, false);
  ask('workspace', 2);
  const batch = await h.next('workspaceEdit');
  assert.equal(batch.virtualChanges[0].text, open.text);
  assert.equal(batch.virtualChanges[0].crlf, true);
  h.send({ type: 'virtualChanged', uri, model, version: 3, crlf: true, text, dirty: true });
  h.result(batch);
  assert.equal((await h.message()).text, open.text);
  await h.stop();
});

test('a save participant can convert a single-line model without a text delta', async t => {
  const { h, doc, ask } = await setup(t, 'hello', false);
  ask('saveHook', 2);
  await h.message();
  h.send({ type: 'prepareSave', reason: 'manual', session: 14, path: doc.path, version: 3 });
  const edit = await h.next('edit');
  assert.equal(edit.crlf, true);
  assert.equal(edit.text, doc.text);
  assert.equal(edit.saveSession, 14);
  h.send({ ...doc, version: 4, crlf: true, dirty: true });
  h.result(edit);
  assert.deepEqual(await h.next('preparedSave'), { type: 'preparedSave', path: doc.path, session: 14, version: 4 });
  await h.stop();
});

test('a resource edit preserves its requested EOL through rename and insertion', async t => {
  const { p, h, doc, ask } = await setup(t, 'original', false);
  const next = join(p.root, 'renamed.txt');
  ask('rename', 2, next);
  const rename = await h.next('resourceEdit');
  assert.deepEqual(rename.operations, [{ operation: 'rename', path: doc.path, newPath: next }]);
  assert.deepEqual(rename.changes, [{ path: next, version: 3, text: 'first\r\noriginal', crlf: true }]);
  h.result(rename, null, false);
  assert.equal((await h.message()).ok, false);
  await h.stop();
});
