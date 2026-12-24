import assert from 'node:assert/strict';
import { test } from 'node:test';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { launch, project } from './helpers.mjs';

const fixture = resolve('test/untitled-fixture');
const command = (h, ...args) => h.send({ type: 'command', id: 'test.untitled', args });
const run = (h, ...args) => { command(h, ...args); return h.message(); };
const textTab = (id, path, title) => ({ id, kind: 'text', path, title });
const tabs = (h, ...items) => h.send({
  type: 'tabs', active: items.length - 1, tabs: items,
  groups: [{ id: 1, indices: items.map((_, index) => index), active: items.length - 1 }],
});
const show = async h => {
  command(h, 'show');
  const open = await h.next('virtualDocument');
  tabs(h, { id: 'draft', kind: 'virtual', uri: open.uri, title: open.title, writable: open.writable });
  h.result(open);
  const state = await h.message();
  assert.equal(state.same, true);
  assert.equal(state.active, true);
  return { open, state };
};

test('workspace.openTextDocument creates separate background drafts without changing the active editor', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  h.send({ type: 'document', path: p.path, version: 1, text: 'source', languageId: 'javascript', active: true });
  tabs(h, textTab('native', null, 'Untitled-1'), textTab('file', p.path, 'test.js'));
  const draft = await run(h, 'create', { content: '😀\r\nβ', language: 'typescript', encoding: 'utf16le' });
  assert.deepEqual(draft, {
    uri: 'untitled:Untitled-2', text: '😀\r\nβ', version: 1,
    language: 'typescript', encoding: 'utf16le', dirty: true, draft: true, closed: false, tracked: true,
    active: false, events: ['open'],
  });
  assert.equal((await h.next('reserveUntitled')).number, 2);
  assert.equal(await run(h, 'lookup'), true);
  const edit = await run(h, 'edit', 'before ');
  assert.equal(edit.ok, true);
  assert.equal(edit.text, 'before 😀\r\nβ');
  assert.equal(edit.version, 2);
  assert.deepEqual(edit.events, [['change', 'before ']]);
  const blank = await run(h, 'create');
  assert.equal(blank.uri, 'untitled:Untitled-3');
  assert.equal(blank.language, 'plaintext');
  assert.equal(blank.encoding, 'utf8');
  assert.equal(blank.dirty, true);
  assert.equal(blank.text, '');
  assert.equal(blank.active, false);
  for (const type of ['virtualDocument', 'workspaceEdit', 'open']) assert.ok(!h.pendingTypes().includes(type));
  await h.stop();
});

test('a new document has the language of the settings, which can be that of the editor in front', async t => {
  for (const [usual, expected] of [['markdown', 'markdown'], ['nothing', 'plaintext'], ['${activeEditorLanguage}', 'javascript']]) {
    const p = project(t);
    mkdirSync(join(p.root, '.vscode'), { recursive: true });
    writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({ 'files.defaultLanguage': usual }));
    const h = await launch(t, p, fixture);
    h.send({ type: 'document', path: p.path, version: 1, text: 'source', languageId: 'javascript', active: true });
    tabs(h, textTab('file', p.path, 'test.js'));
    assert.equal((await run(h, 'create')).language, expected);
    assert.equal((await run(h, 'create', { language: 'css' })).language, 'css');
    await h.stop();
  }
});

test('showTextDocument uses the edited model, supports a language change, then retires it on discard', async t => {
  const h = await launch(t, project(t), fixture);
  await run(h, 'create', { content: 'a\r\nb', language: 'javascript', encoding: 'utf8bom' });
  await run(h, 'edit', '😀');
  const { open, state } = await show(h);
  const { uri, model } = open;
  assert.equal(open.text, '😀a\r\nb');
  assert.equal(open.writable, true);
  assert.equal(open.preview, false);
  assert.deepEqual(open.draft, { encoding: 'utf8bom', associated: false });
  assert.equal(open.version, 2);
  assert.equal(state.column, 1);
  assert.deepEqual(state.events, []);
  command(h, 'cursor', 2);
  assert.deepEqual(await h.next('editorOptions'), { type: 'editorOptions', path: uri, version: 2, options: { cursorStyle: 2 } });
  assert.equal(await h.message(), 2);
  command(h, 'changeMode', 'markdown');
  const updated = await h.next('virtualDocument');
  assert.equal(updated.requestId, undefined);
  assert.equal(updated.languageId, 'markdown');
  assert.deepEqual((await h.message()).events, ['close', 'open']);
  command(h, 'append', '字');
  const request = await h.next('workspaceEdit');
  assert.deepEqual(request.virtualChanges, [{ uri, model, version: 2, text: '😀a\r\nb字',
    spans: [{ start: 5, end: 5, length: 1 }] }]);
  const changed = { type: 'virtualChanged', uri, model, dirty: true, crlf: true };
  h.send({ ...changed, version: 3, text: '😀a\nb字' });
  h.result(request);
  assert.equal(await h.message(), true);
  h.send({ ...changed, version: 4, model: model + 1, text: 'stale' });
  assert.equal((await run(h, 'info')).text, '😀a\r\nb字');
  tabs(h);
  const closed = await run(h, 'info');
  assert.equal(closed.tracked, false);
  assert.equal(closed.closed, true);
  assert.deepEqual(closed.events, ['close']);
  await h.stop();
});

test('background draft and file changes commit only after the native batch succeeds', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  await run(h, 'create', { content: 'input' });
  for (const ok of [false, true]) {
    command(h, 'edit', 'new ', p.path);
    const request = await h.next('workspaceEdit');
    assert.equal(request.changes[0].text, 'new source');
    assert.deepEqual(request.virtualChanges, []);
    h.result(request, null, ok);
    const state = await h.message();
    assert.equal(state.ok, ok);
    assert.equal(state.text, ok ? 'new input' : 'input');
    assert.deepEqual(state.events, ok ? [['change', 'new ']] : []);
  }
  await h.stop();
});

test('untitled save validates the model, supports cancellation, Save All and Save As handoff', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const path = join(p.root, 'chosen #.txt');
  const { uri } = await run(h, 'create', { content: 'unsaved' });
  assert.equal(await run(h, 'saveAll', false), true);
  command(h, 'saveAll', true);
  const open = await h.next('virtualDocument');
  assert.equal(open.preserveFocus, true);
  tabs(h, { id: 'draft', kind: 'virtual', uri, title: open.title, writable: true });
  h.result(open);
  for (const op of ['saveAll', 'save', 'saveAs', 'saveToFile']) {
    if (op !== 'saveAll') command(h, op);
    const prompt = await h.next('saveAsRequest');
    assert.deepEqual(prompt.target, { kind: 'virtual', uri, model: open.model, version: open.version });
    if (op !== 'saveToFile') {
      h.result(prompt, null, false);
      assert.equal(await h.message(), op === 'saveAs' ? null : false);
      assert.equal((await run(h, 'info')).dirty, true);
    } else {
      h.send({ type: 'document', path, version: 8, text: 'unsaved', languageId: 'plaintext', active: true });
      h.send({ type: 'save', path });
      tabs(h, textTab('file', path, 'chosen #.txt'));
      h.result(prompt, { path });
      assert.equal(await h.message(), path);
      assert.equal((await run(h, 'info')).closed, true);
    }
  }
  await h.stop();
});

test('named drafts refuse occupied paths, preserve encoding and never write without a native prompt', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  assert.match((await run(h, 'named', p.path)).error, /already exists/);
  const name = join(p.root, 'future.js');
  const doc = await run(h, 'named', name, { encoding: 'utf16be' });
  assert.equal(doc.encoding, 'utf16be');
  assert.equal(doc.language, 'javascript');
  assert.equal(doc.draft, true);
  assert.equal(doc.dirty, true);
  const { open } = await show(h);
  assert.equal(open.title, 'future.js');
  assert.deepEqual(open.draft, { associated: true, encoding: 'utf16be', path: open.uri.startsWith('untitled:') && name });
  assert.equal(existsSync(name), false);
  await h.stop();
});
