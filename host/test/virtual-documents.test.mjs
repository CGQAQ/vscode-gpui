import assert from 'node:assert/strict';
import { test } from 'node:test';
import { resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const uri = 'snapshot://project/notes.txt?ref%3Dmain#v1';
const fixture = resolve('test/virtual-fixture');
const editor = (id, uri) => ({ id, kind: 'virtual', uri, title: 'notes.txt' });
const empty = { type: 'tabs', active: -1, tabs: [], groups: [{ id: 1, indices: [], active: -1 }] };

test('extensions know which file systems can be written', async t => {
  const h = await launch(t, project(t), fixture);
  h.command('test.fileSystems');
  assert.deepEqual(await h.message(), [true, true, null]);
  await h.stop();
});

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
  h.send({ type: 'editorTitleCommand', command: 'test.inspectSnapshot', groupId: 2, mask: 2, resourceUri: uri });
  const result = await h.message();
  assert.equal(result.resource, uri);
  assert.equal(result.selected, 'Revised');
  assert.equal(result.active, uri);
  h.send(empty);
  h.command('test.inspectSnapshot');
  assert.equal((await h.message()).documents.includes(uri), false);
  await h.stop();
});

test('the results of a Search Editor are the document of the active editor', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const path = 'search-editor:#1';
  h.send({ type: 'document', path, active: true, text: '1 result - 1 file\n\na.txt:\n  1: needle\n', languageId: 'search-result', version: 1 });
  h.send({ type: 'tabs', active: 0, tabs: [{ id: 'text:' + path, kind: 'searchEditor', title: 'Search: needle', text: path }],
    groups: [{ id: 1, indices: [0], active: 0 }] });
  h.send({ type: 'selection', path, tabId: 'text:' + path, version: 1, anchor: { line: 3, character: 5 }, activePosition: { line: 3, character: 11 }, secondary: [] });
  h.command('test.inspectSnapshot');
  const { active, documents, selected } = await h.message();
  assert.equal(active, path);
  assert.ok(documents.includes(path));
  assert.equal(selected, 'needle');
  h.send(empty);
  h.command('test.inspectSnapshot');
  assert.equal((await h.message()).active, undefined);
  await h.stop();
});

test('a text of the editor itself opens as a read-only document and can be another one later', async t => {
  const h = await launch(t, project(t), fixture);
  const own = 'code-gpui-merge-base:/work/notes.py';
  const show = text => h.send({ type: 'showText', uri: own.replace(':/', ':///'), text, title: 'notes.py (Base)',
    resourceLabel: 'work/notes.py', languageId: 'python' });
  show('one\r\ntwo\r\n');
  const open = await h.next('virtualDocument');
  assert.equal(open.uri, own);
  assert.deepEqual([open.title, open.resourceLabel], ['notes.py (Base)', 'work/notes.py']);
  assert.equal(open.languageId, 'python');
  assert.equal(open.writable, false);
  assert.equal(open.text, 'one\r\ntwo\r\n');
  h.send({ type: 'tabs', active: 0, tabs: [editor('base', own)], groups: [{ id: 1, indices: [0], active: 0 }] });
  h.send({ type: 'virtualSelection', uri: own, version: 1, anchor: { line: 0, character: 0 }, activePosition: { line: 0, character: 0 } });
  h.result(open);
  h.command('test.inspectSnapshot');
  const seen = await h.message();
  assert.equal(seen.active, own);
  assert.ok(seen.documents.includes(own));
  show('three\n');
  // The open editor gets the text first, and then it is shown.
  assert.equal((await h.next('virtualDocument')).requestId, undefined);
  const next = await h.next('virtualDocument');
  assert.equal(next.text, 'three\n');
  assert.equal(next.model, open.model);
  assert.ok(next.version > open.version);
  h.result(next);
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

async function scratch(t) {
  const h = await launch(t, project(t), fixture);
  h.command('test.openScratch');
  const open = await h.next('virtualDocument');
  assert.equal(open.writable, true);
  assert.equal(open.text, 'Hello 😀\r\nWorld');
  const { model, uri } = open;
  h.send({ type: 'tabs', active: 0, tabs: [editor('scratch', uri)] });
  h.result(open);
  let version = 1;
  function change(text, reload) {
    h.send({ type: 'virtualChanged', uri, model, version: ++version, text, dirty: !reload, reload });
  }
  const write = () => h.send({ type: 'virtualWrite', uri, model, version, session: 9 });
  const info = () => { h.command('test.scratchInfo'); return h.message(); };
  return { h, uri, model, change, write, info };
}

test('file provider supports editor edits, workspace edits, save, BOM and CRLF, and rejects stale model echoes', async t => {
  const { h, uri, model, change, write, info } = await scratch(t);
  h.command('test.scratchEdit');
  for (const text of ['Hello there\r\nWorld', 'Hello there\r\nWorld!']) {
    const edit = await h.next('workspaceEdit');
    assert.deepEqual(edit.changes, []);
    assert.equal(edit.virtualChanges[0].text, text);
    change(text.replaceAll('\r\n', '\n'));
    h.result(edit);
  }
  const save = await h.next('virtualSaveRequest');
  assert.equal(save.version, 3);
  write();
  const result = await h.next('virtualWritten');
  assert.equal(result.error, undefined);
  h.result(save);
  assert.deepEqual(await h.message(), { edit: true, applied: true, saved: true });
  h.send({ type: 'virtualChanged', uri, model: model + 1, version: 4, text: 'stale', dirty: true });
  assert.deepEqual(await info(), { text: 'Hello there\r\nWorld!', encoding: 'utf16be', writes: 1, saves: 1,
    hex: Buffer.from('\uFEFFHello there\r\nWorld!', 'utf16le').swap16().toString('hex'), dirty: false });
  await h.stop();
});

test('provider edit conflicts keep drafts until a version-checked revert', async t => {
  const { h, uri, model, change, write, info } = await scratch(t);
  change('draft');
  h.command('test.scratchExternal');
  assert.equal((await info()).text, 'draft');
  write();
  assert.match((await h.next('virtualWritten')).error, /changed outside/);
  assert.equal((await info()).writes, 0);
  h.send({ type: 'virtualRevert', uri, model, version: 2 });
  const edit = await h.next('workspaceEdit');
  const [reload] = edit.virtualChanges;
  assert.equal(reload.text, 'External');
  assert.equal(reload.force, true);
  change(reload.text, reload.reload);
  h.result(edit);
  assert.equal((await info()).dirty, false);
  assert.equal((await info()).text, 'External');
  await h.stop();
});

test('provider write checks permissions again before saving and opens protected resources read-only', async t => {
  const { h, change, write, info } = await scratch(t);
  change('draft');
  h.command('test.lockScratch');
  await info();
  write();
  assert.match((await h.next('virtualWritten')).error, /read-only/);
  assert.equal((await info()).dirty, true);
  h.send({ type: 'command', id: 'test.virtualOpen', args: ['scratch://project/locked.txt'] });
  const file = await h.next('virtualDocument');
  assert.equal(file.writable, false);
  h.result(file);
  await h.stop();
});

test('typing during a provider write keeps newer edits dirty and allows a subsequent save', async t => {
  const { h, change, write, info } = await scratch(t);
  change('first');
  h.command('test.delayScratch');
  await info();
  write();
  assert.deepEqual(await h.message(), { writing: true });
  change('second');
  h.command('test.resumeScratch');
  assert.equal((await h.next('virtualWritten')).error, undefined);
  const pending = await info();
  assert.equal(pending.dirty, true);
  assert.equal(pending.text, 'second');
  assert.equal(pending.hex, Buffer.from('\uFEFFfirst', 'utf16le').swap16().toString('hex'));
  write();
  assert.equal((await h.next('virtualWritten')).error, undefined);
  const saved = await info();
  assert.equal(saved.dirty, false);
  assert.equal(saved.hex, Buffer.from('\uFEFFsecond', 'utf16le').swap16().toString('hex'));
  await h.stop();
});

test('all texts of the editor playground are documents while its tab is open', async t => {
  const h = await launch(t, project(t), fixture);
  const uris = ['walkThroughSnippet:/playground/a.js', 'walkThroughSnippet:/playground/b.css'];
  const texts = [
    { uri: uris[0], text: 'let a = 1;\n', languageId: 'javascript' },
    { uri: uris[1], text: 'a { }\n', languageId: 'css' },
  ];
  h.send({ type: 'playground', texts });
  const known = (await h.next('playground')).texts;
  assert.deepEqual(known.map(({ uri, version, text }) => ({ uri, version, text })),
    texts.map(({ uri, text }) => ({ uri, version: 1, text })));
  const [first, second] = known;
  const page = { type: 'tabs', active: 0, groups: [{ id: 1, indices: [0], active: 0 }],
    tabs: [{ ...editor('playground', uris[0]), title: 'Editor Playground', waiting: [uris[1]] }] };
  h.send(page);
  const change = { type: 'virtualChanged', dirty: false };
  h.send({ ...change, uri: uris[1], model: second.model, version: 2, text: 'b { }\n' });
  h.command('test.inspectSnapshot');
  const open = await h.message();
  assert.equal(open.active, uris[0]);
  assert.equal(open.text, 'let a = 1;\n');
  assert.deepEqual(open.documents.filter(key => uris.includes(key)), uris);

  // A second message keeps what is there.
  h.send({ type: 'playground', texts });
  assert.deepEqual((await h.next('playground')).texts, [first, { ...second, version: 2, text: 'b { }\n' }]);
  h.send(empty);
  h.command('test.inspectSnapshot');
  const closed = (await h.message()).documents;
  assert.equal(closed.some(key => uris.includes(key)), false);
  await h.stop();
});
