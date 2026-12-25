// Extensions have an editor for every text on the screen, not only in tabs.
import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

const at = (line, character) => ({ line, character });
const none = [[at(0, 0), at(0, 0)]];
const lines = (first, last) => [{ start: at(first, 0), end: at(last, 0) }];

async function open(t) {
  const p = project(t);
  const h = await launch(t, p, resolve('test/seen-editors-fixture'));
  const run = async (...args) => {
    h.send({ type: 'command', id: 'seen.run', args });
    return h.message();
  };
  await run('events');
  const path = name => join(p.root, name);
  const tabs = tab => h.send({ type: 'tabs', active: tab ? 0 : -1, tabs: tab ? [tab] : [], groups: [{ id: 1, active: tab ? 0 : -1, indices: tab ? [0] : [] }] });
  /** What the window says about the editors that are no tabs. */
  const more = (editors, texts, active) => h.send({ type: 'moreEditors', active, texts,
    editors: editors.map(editor => ({ version: 1, selections: none, ranges: [], ...editor })) });
  return { h, p, run, path, tabs, more };
}
const output = { id: 'more:output', uri: 'output:Seen', languageId: 'Log', lineNumbers: 0 };

test('the output is an editor while it shows', async t => {
  const { h, run, tabs, more } = await open(t);
  tabs();
  more([{ ...output, ranges: lines(0, 1) }], [{ id: output.id, version: 1, text: 'one word\n' }]);
  assert.deepEqual(await run('list'), [['output:Seen', 'Log', null]]);
  assert.equal(await run('active'), null);
  assert.deepEqual(await run('ranges', 'output:Seen'), [[0, 0, 1, 0]]);
  await run('mark', 'word');
  const { update } = await h.next('decorations');
  assert.equal(update.kind, 'register');
  const set = async () => {
    const { update } = await h.next('decorations');
    return [update.kind, update.path, update.version, update.ranges];
  };
  assert.deepEqual(await set(), ['set', output.id, 1, [[0, 4, 0, 8]]]);

  // More text comes in parts, and the keyboard can be there.
  await run('events');
  const end = [[at(2, 0), at(2, 0)]];
  more([{ ...output, version: 2, selections: end, ranges: lines(0, 2), source: 'keyboard' }], [{ id: output.id, version: 2, after: 1, text: 'a word\n' }], output.id);
  assert.deepEqual(await set(), ['set', output.id, 2, [[0, 4, 0, 8], [1, 2, 1, 6]]]);
  assert.equal(await run('text', 'output:Seen'), 'one word\na word\n');
  assert.equal(await run('active'), 'output:Seen');
  assert.deepEqual(await run('events'), [['active', 'output:Seen'], ['selection', 'output:Seen', [[2, 0, 2, 0]], 'Keyboard'], ['ranges', 'output:Seen', [[0, 0, 2, 0]]]]);
  await run('reveal', 'output:Seen', 1, 1);
  const { type, id, version, kind, start } = await h.next('moreReveal');
  assert.deepEqual({ type, id, version, kind, start }, { type: 'moreReveal', id: output.id, version: 2, kind: 1, start: at(1, 0) });
  await run('select', 'output:Seen', [0, 1, 0, 2], [1, 0, 1, 0]);
  assert.deepEqual((await h.next('moreSelect')).selections, [[at(0, 1), at(0, 2)], [at(1, 0), at(1, 0)]]);
  assert.equal(await run('insert', 'output:Seen', 'x'), false);

  // A closed panel has none.
  more([]);
  assert.deepEqual(await run('list'), []);
  assert.deepEqual(await run('documents'), []);
  assert.equal(await run('active'), null);
  await h.stop();
});

test('languages answer for editors without a tab', async t => {
  const { h, run, path, tabs, more } = await open(t);
  writeFileSync(path('a.txt'), 'one word\n');
  tabs();
  const peek = { id: 'more:peek', uri: fileUri(path('a.txt')), languageId: 'plaintext', version: 0 };
  more([{ ...output, version: 4 }, peek], [{ id: output.id, version: 4, text: 'the end\n' }]);
  while ((await run('list')).length < 2);
  await run('hovers');
  let id = 0;
  const hover = async (path, version, character) => {
    h.send({ type: 'language', feature: 'hover', id: ++id, path, version, position: at(0, character) });
    const reply = await h.next('lookup');
    assert.deepEqual([reply.id, reply.path, reply.version], [id, path, version]);
    return reply.hovers?.map(({ contents, range }) => [contents.map(({ value }) => value), range?.start.character]);
  };
  assert.deepEqual(await hover(output.id, 4, 5), [[['**Log**', 'output:Seen end'], 4]]);
  assert.deepEqual(await hover(peek.id, 0, 1), [[['**plaintext**', 'a.txt one'], 0]]);
  // The window has another text by now, or the editor is gone.
  assert.equal(await hover(output.id, 3, 5), undefined);
  more([peek]);
  await run('events');
  assert.equal(await hover(output.id, 4, 5), undefined);
  await h.stop();
});

test('the texts of a merge are editors, and languages answer about them', async t => {
  const { h, run, path, tabs, more } = await open(t);
  tabs();
  const input = (name, number) => ({ id: `more:merge ${name} ${number}`, version: 0, languageId: 'plaintext', ranges: lines(0, 1),
    uri: fileUri(path('a.txt')).replace('file:', `code-gpui-merge-${name}:`) });
  const [left, right] = [input('left', 7), input('right', 8)];
  more([left, right], [{ id: left.id, version: 0, text: 'a #3366cc\n' }, { id: right.id, version: 0, text: 'word\n' }], right.id);
  assert.deepEqual(await run('list'), [['git:a.txt@:2', 'plaintext', null], ['git:a.txt@:3', 'plaintext', null]]);
  assert.equal(await run('active'), 'git:a.txt@:3');
  assert.equal(await run('insert', 'git:a.txt@:3', 'x'), false);
  await run('hints');
  let session = 0;
  const ask = async (type, id, more) => {
    h.send({ type, session: ++session, path: id, version: 0, view: 7, ...more });
    const reply = await h.next(type);
    assert.deepEqual([reply.session, reply.path, reply.version], [session, id, 0]);
    return reply.items;
  };
  const colors = await ask('documentColors', left.id);
  assert.deepEqual(colors.map(({ range }) => [range.start.character, range.end.character]), [[2, 9]]);
  assert.deepEqual(await ask('documentColors', right.id), []);
  const [hint] = await ask('inlayHints', right.id, { start: at(0, 0), end: at(1, 0) });
  assert.equal(hint.label, ' in git:a.txt@:3');
  // Nobody asks about a merge that is gone.
  more([]);
  await run('list');
  assert.deepEqual(await ask('documentColors', left.id), []);
  await h.stop();
});

test('both sides of a comparison are editors, also with versions from Git', async t => {
  const { h, run, path, tabs, more } = await open(t);
  const original = fileUri(path('a.txt')).replace('file:', 'code-gpui-head:');
  const modified = original.replace('head', 'index');
  const tab = { id: 'review', kind: 'diff', title: 'Review', original, modified, diffVersion: 7 };
  h.send({ type: 'diffDocument', tabId: tab.id, original, modified, version: 7, before: 'a word\n', text: 'one\ntwo word\n' });
  tabs(tab);
  h.send({ type: 'visibleRanges', tabId: tab.id, modified, version: 7, ranges: lines(0, 2) });
  const left = { id: 'more:review old', uri: original, side: 'old', version: 7, ranges: lines(0, 1) };
  const right = { id: 'more:review new', tabId: tab.id, modified, version: 7 };
  more([left, right]);
  assert.deepEqual(await run('list'), [['git:a.txt@', 'plaintext', 1], ['git:a.txt@HEAD', 'plaintext', null]]);
  assert.deepEqual([await run('active'), await run('text', 'git:a.txt@')], ['git:a.txt@', 'one\ntwo word\n']);
  await run('mark', 'word');
  const updates = [];
  while (updates.length < 2) {
    const { update } = await h.next('decorations');
    if (update.kind === 'set') updates.push([update.path, update.tabId ?? null, update.version, update.ranges]);
  }
  assert.deepEqual(updates.sort(), [[modified, 'review', 7, [[1, 4, 1, 8]]], [left.id, null, 7, [[0, 2, 0, 6]]]].sort());
  await run('events');
  more([left, { ...right, selections: [[at(1, 0), at(1, 3)]], source: 'mouse' }]);
  assert.deepEqual(await run('events'), [['selection', 'git:a.txt@', [[1, 0, 1, 3]], 'Mouse']]);
  await run('select', 'git:a.txt@', [0, 0, 0, 1]);
  assert.equal((await h.next('moreSelect')).id, right.id);
  // The keyboard is in the original.
  more([left, right], [], left.id);
  assert.deepEqual([await run('active'), await run('text', 'git:a.txt@HEAD')], ['git:a.txt@HEAD', 'a word\n']);
  tabs();
  more([]);
  assert.deepEqual(await run('list'), []);
  await h.stop();
});

test('a file that only a peek or a list shows can be changed', async t => {
  const { h, run, path, tabs, more } = await open(t);
  writeFileSync(path('b.txt'), 'some word\n');
  tabs();
  const peek = { id: 'more:peek b.txt', uri: fileUri(path('b.txt')), ranges: lines(0, 1) };
  more([peek], [], peek.id);
  let list;
  do list = await run('list'); while (!list.length);
  assert.deepEqual([list, await run('active'), await run('text', 'b.txt')], [[['b.txt', 'plaintext', null]], 'b.txt', 'some word\n']);
  // The window can still have an earlier text of the file, so it hears how long this one is.
  await run('mark', 'word');
  let update;
  do ({ update } = await h.next('decorations')); while (update.kind !== 'set');
  assert.deepEqual([update.path, update.size, update.ranges], [peek.id, 'some word\n'.length, [[0, 5, 0, 9]]]);
  h.send({ type: 'command', id: 'seen.run', args: ['insert', 'b.txt', 'x'] });
  const change = await h.next('workspaceEdit');
  assert.deepEqual(change.changes.map(change => [change.path, change.text]), [[path('b.txt'), 'xsome word\n']]);
  h.result(change);
  assert.equal(await h.message(), true);

  // The file opens, and closes again. The peek has it all the time.
  const document = { type: 'document', path: path('b.txt'), version: 1, languageId: 'plaintext', text: 'xsome word\n', dirty: true, active: true };
  h.send(document);
  tabs({ id: 'text:1', kind: 'text', path: path('b.txt'), title: 'b.txt', dirty: true });
  more([peek]);
  assert.deepEqual(await run('list'), [['b.txt', 'plaintext', null], ['b.txt', 'plaintext', 1]]);
  h.send({ type: 'command', id: 'seen.run', args: ['insert', 'b.txt', 'y'] });
  const typed = await h.next('edit');
  assert.deepEqual([typed.path, typed.text], [path('b.txt'), 'yxsome word\n']);
  h.result(typed);
  assert.equal(await h.message(), true);
  h.send({ type: 'close', path: path('b.txt') });
  tabs();
  do list = await run('list'); while (list.length !== 1);
  assert.equal(await run('text', 'b.txt'), 'some word\n');
  await h.stop();
});

test('both halves of a split editor are editors, and the one in use has the column', async t => {
  const { h, run, path, tabs, more } = await open(t);
  const file = path('c.txt');
  h.send({ type: 'document', path: file, version: 3, languageId: 'plaintext', text: 'one\na word\n', dirty: false, active: true });
  tabs({ id: 'text:1', kind: 'text', path: file, title: 'c.txt', dirty: false });
  const half = { id: 'more:half 1', uri: fileUri(file), version: 3, languageId: 'plaintext', ranges: lines(1, 2), selections: [[at(1, 0), at(1, 1)]] };
  more([half]);
  assert.deepEqual(await run('list'), [['c.txt', 'plaintext', null], ['c.txt', 'plaintext', 1]]);
  assert.deepEqual([await run('active'), await run('ranges', 'c.txt'), await run('selections', 'c.txt')], ['c.txt', [[1, 0, 2, 0]], [[1, 0, 1, 1]]]);
  await run('mark', 'word');
  const marked = [];
  while (marked.length < 2) {
    const { update } = await h.next('decorations');
    if (update.kind === 'set') marked.push([update.path, update.tabId ?? null, update.ranges]);
  }
  assert.deepEqual(marked.sort(), [[file, null, [[1, 2, 1, 6]]], [half.id, null, [[1, 2, 1, 6]]]].sort());
  await run('select', 'c.txt', [0, 0, 0, 3]);
  assert.equal((await h.next('moreSelect')).id, half.id);
  await run('options', 'c.txt', { tabSize: 7 });
  const { path: changed, tabId, options } = await h.next('editorOptions');
  assert.deepEqual([changed, tabId, options], [file, undefined, { tabSize: 7 }]);
  // An edit goes to the text that both show.
  h.send({ type: 'command', id: 'seen.run', args: ['insert', 'c.txt', 'x'] });
  const typed = await h.next('edit');
  assert.deepEqual([typed.path, typed.text], [file, 'xone\na word\n']);
  h.result(typed);
  assert.equal(await h.message(), true);
  await run('events');
  more([]);
  assert.deepEqual(await run('list'), [['c.txt', 'plaintext', 1]]);
  assert.deepEqual(await run('events'), [['visible', 1]]);

  // The default settings beside a file can have the keyboard.
  const defaults = { id: 'more:half 1', uri: 'vscode://defaultsettings/defaultSettings.jsonc', version: 0, languageId: 'jsonc' };
  more([defaults], [{ id: defaults.id, version: 0, text: '{}\n' }], defaults.id);
  assert.deepEqual([await run('active'), await run('text', 'vscode:defaultSettings.jsonc')], ['vscode:defaultSettings.jsonc', '{}\n']);
  await h.stop();
});
