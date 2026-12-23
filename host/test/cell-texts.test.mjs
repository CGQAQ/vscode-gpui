// The cells of a notebook get the same answers from languages as files do,
// and edits can reach several of them.
import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project, suggestions } from './helpers.mjs';

const pos = (line, character) => ({ line, character });
const notes = ['let one\nbad word\n', 'use one\n', 'plain one'];

async function open(t, cells, env, ...extensions) {
  const p = project(t);
  p.env = env;
  const h = await launch(t, p, '../examples/notebook-extension', ...extensions);
  const path = join(p.root, 'cells.gpnb');
  writeFileSync(path, JSON.stringify({ cells }));
  h.send({ type: 'notebook', op: 'open', path });
  const { event } = await h.next('notebook');
  const { before, after } = event.address;
  const key = handle => before + 'W' + handle + after;
  const versions = new Map(event.cells.map(({ handle, version }) => [handle, version]));
  let active = 0, session = 0;
  const enter = (handle, position) => {
    active = handle;
    h.send({ type: 'tabs', active: 0, tabs: [{ id: 'book', kind: 'notebook', path, notebookId: event.id, viewType: event.viewType,
      cell: handle === undefined ? undefined : key(handle), title: 'cells.gpnb', dirty: false }], groups: [{ id: 1, active: 0, indices: [0] }] });
    if (position) h.send({ type: 'selection', path: key(handle), version: versions.get(handle), anchor: position, activePosition: position });
    editor.position = position;
  };
  const send = (type, extra) => h.send({ type, path: key(active), version: versions.get(active), session: ++session,
    position: editor.position, ...extra });
  const write = (handle, text) => {
    versions.set(handle, versions.get(handle) + 1);
    h.send({ type: 'notebook', op: 'text', id: event.id, handle, text, version: versions.get(handle) });
  };
  async function ask(type, extra) {
    send(type, extra);
    const reply = await h.next({ language: 'lookup', signature: 'signatures', complete: 'completions' }[type] ?? type);
    assert.deepEqual([reply.path, reply.version], [key(active), versions.get(active)]);
    return reply;
  }
  async function run(name, ...args) {
    h.send({ type: 'command', id: 'texts.run', args: [name, ...args] });
    return h.message();
  }
  const op = (op, args) => h.send({ type: 'notebook', op, id: event.id, ...args });
  const editor = { h, p, path, event, key, versions, enter, send, write, ask, run, op, ...suggestions(h) };
  return editor;
}

const memo = t => open(t, notes.map((text, i) => ({ language: i < 2 ? 'notes' : 'plaintext', text })), undefined,
  resolve('test/texts-fixture'));

test('every language feature answers for a cell', async t => {
  const { h, key, enter, send, ask, run } = await memo(t);
  const { items } = await h.next('diagnostics');
  assert.deepEqual(items.map(({ path, message, line }) => [path, message, line]), [[key(0), 'This word is bad', 1]]);
  enter(0, pos(0, 5));
  assert.equal(await run('active'), key(0));
  const scheme = 'vscode-notebook-cell';
  assert.equal((await ask('language', { feature: 'hover', id: 1 })).markdown, 'The word **one** in ' + scheme);
  const suggested = await ask('complete', { anchor: pos(0, 5) });
  assert.equal(suggested.items.find(item => item.label === 'alphabet').detail, scheme);
  assert.equal((await ask('signature')).signatures[0].label, 'algebra(x) in ' + scheme);
  const all = { start: pos(0, 0), end: pos(2, 0) };
  assert.equal((await ask('inlayHints', all)).items.length, 1);
  assert.equal((await ask('semanticTokens', all)).data.length, 5);
  assert.equal((await ask('codeLenses')).items.length, 1);
  assert.equal((await ask('documentHighlights')).items.length, 1);
  send('codeActions', { purpose: 'lightbulb', start: pos(1, 0), end: pos(1, 0) });
  assert.equal((await h.next('codeActions')).count, 1);

  // Definitions and references are in other cells, whose text comes along.
  enter(1, pos(0, 5));
  const { links } = await ask('language', { feature: 'definition', id: 2 });
  assert.deepEqual(links.map(link => link.targetUri), [key(0)]);
  const found = await ask('language', { feature: 'references', ask: 3 });
  assert.deepEqual(found.links.map(link => link.targetUri), [key(0), key(1)]);

  // The list of cells has no active text editor.
  enter();
  assert.equal(await run('active'), null);
  await h.stop();
});

test('each cell on the screen is a visible text editor', async t => {
  const { key, enter, run, op, h } = await memo(t);
  const shown = async (...cells) => assert.deepEqual((await run('visible')).sort(), cells.map(i => [key(i), null]));
  enter();
  await shown();
  op('viewport', { start: 0, end: 2 });
  await shown(0, 1);
  enter(1, pos(0, 1));
  await shown(0, 1);
  op('viewport', { start: 1, end: 3 });
  await shown(1, 2);
  op('arrange', { order: [0, 1], cells: [] });
  await shown(1);
  op('close');
  await shown();
  await h.stop();
});

test('a new name reaches every cell, and edits need the current version', async t => {
  const { h, key, versions, enter, send, write } = await memo(t);
  enter(1, pos(0, 5));
  write(0, 'let one\n\n');
  send('language', { feature: 'renameSymbol', anchor: pos(0, 5) });
  h.result(await h.next('pick'), 'two');
  const edit = await h.next('workspaceEdit');
  assert.deepEqual(edit.changes.map(({ path, version, text }) => [path, version, text]),
    [[key(0), 2, 'let two\n\n'], [key(1), 1, 'use two\n']]);
  h.result(edit);
  write(0, 'let two\n');
  assert.equal(versions.get(0), 3);
  send('language', { feature: 'renameSymbol', anchor: pos(0, 5), version: 0 });
  h.command('texts.info');
  const info = await h.message();
  assert.deepEqual(info.filter(doc => doc.language === 'notes').map(doc => [doc.uri, doc.text]),
    [[key(0), 'let two\n'], [key(1), 'use one\n']]);
  await h.stop();
});

test('cells come, go and change their language with the notebook', async t => {
  const { h, key, versions, enter, ask, run, op } = await memo(t);
  enter(1, pos(0, 5));
  op('arrange', { order: [0, 3, 2], cells: [{ handle: 3, language: 'notes', markup: false, text: 'let new\n', version: 1 }] });
  assert.equal(await run('active'), null);
  versions.set(3, 1);
  enter(3, pos(0, 5));
  assert.match((await ask('language', { feature: 'hover', id: 1 })).markdown, /new/);
  op('language', { handle: 3, language: 'plaintext' });
  assert.equal((await ask('language', { feature: 'hover', id: 2 })).markdown, '');
  // A cell that undo brings back goes on with its version.
  op('arrange', { order: [0, 1, 2], cells: [{ handle: 1, from: 1, language: 'notes', markup: false, text: 'use one\n', version: 6 }] });
  versions.set(1, 6);
  enter(1, pos(0, 5));
  assert.match((await ask('language', { feature: 'hover', id: 3 })).markdown, /one/);
  // An extension picks another language.
  h.send({ type: 'command', id: 'texts.run', args: ['language', 'plaintext'] });
  const mode = await h.next('mode');
  assert.deepEqual([mode.path, mode.languageId, mode.version], [key(1), 'plaintext', 6]);
  assert.equal(await h.message(), 'plaintext');
  op('close');
  assert.equal(await run('active'), null);
  h.send({ type: 'language', feature: 'hover', id: 4, path: key(1), version: 6, position: pos(0, 5) });
  await h.stop();
});

test('a place in a cell opens its notebook', async t => {
  const { h, op, key, event } = await memo(t);
  op('close');
  h.send({ type: 'openText', uri: key(1), line: 0, character: 4, preview: true });
  const { event: shown, requestId } = await h.next('notebook');
  assert.deepEqual([shown.op, shown.selections, shown.id === event.id], ['opened', [{ start: 1, end: 2 }], false]);
  h.result({ requestId });
  const opened = await h.next('open');
  assert.deepEqual([opened.path, opened.preview], [key(1), true]);
  h.result(opened);
  const { path, anchor } = await h.next('selection');
  assert.deepEqual([path, anchor], [key(1), pos(0, 4)]);
  await h.stop();
});

test('built-in languages take part in cells', async t => {
  const cells = ['.card { color: re }', 'const answer: string = ;'];
  const env = { CODE_GPUI_BUILTIN_CSS: '1', CODE_GPUI_BUILTIN_TYPESCRIPT: '1' };
  const { h, key, enter, ask, op } = await open(t, cells.map((text, i) => ({ language: i ? 'typescript' : 'css', text })), env);
  enter();
  op('viewport', { start: 0, end: 2 });
  for (;;) {
    const { items } = await h.next('diagnostics');
    // TypeScript leaves out what it finds wrong with types, since it does not know the other cells.
    if (items.some(({ path, message }) => path === key(1) && message === 'Expression expected.')) break;
  }
  enter(0, pos(0, 17));
  assert.ok((await ask('complete', { anchor: pos(0, 17) })).items.some(item => item.label === 'red'));
  enter(1, pos(0, 8));
  assert.match((await ask('language', { feature: 'hover', id: 1 })).markdown, /const answer: string/);
  await h.stop();
});
