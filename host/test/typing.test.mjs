import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const ids = ['type', 'replacePreviousChar', 'compositionType', 'compositionStart', 'compositionEnd', 'paste', 'cut'];
const pos = (line, character) => ({ line, character });

async function setup(t, settings) {
  const p = project(t);
  if (settings) {
    mkdirSync(join(p.root, '.vscode'));
    writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  }
  const h = await launch(t, p, resolve('test/typing-fixture'));
  const doc = { type: 'document', path: p.path, tabId: 'text:1', text: 'one two\nthree', version: 3, crlf: false,
    anchor: pos(0, 0), activePosition: pos(0, 0), active: true, languageId: 'plaintext', cursorStyle: 1 };
  h.send(doc);
  const type = (...commands) => h.send({ type: 'typed', commands: commands.map(c => typeof c === 'string' ? ['type', { text: c }] : c) });
  const log = async () => {
    h.send({ type: 'command', id: 'typing.log', args: [] });
    return h.message();
  };
  return { h, doc, type, log };
}

test('an extension that starts on the first key reads it and changes the cursor', async t => {
  const { h, doc, type, log } = await setup(t);
  // Its activation event is known before it runs, so no key is lost.
  assert.deepEqual((await h.next('typingOverrides')).ids, ['type']);
  type('l');
  assert.deepEqual((await h.next('typingOverrides')).ids, ids);
  const options = await h.next('editorOptions');
  assert.deepEqual([options.path, options.version, options.options], [doc.path, 3, { cursorStyle: 2 }]);
  const move = await h.next('editorCommand');
  assert.deepEqual([move.command, move.args, move.path], ['cursorMove', { to: 'right', by: 'character' }, doc.path]);
  h.result({ requestId: move.requestId });
  type('x');
  const removed = await h.next('edit');
  assert.deepEqual([removed.path, removed.text], [doc.path, 'ne two\nthree']);
  h.result({ requestId: removed.requestId });
  assert.deepEqual(await log(), [['type', { text: 'l' }], ['type', { text: 'x' }]]);
  await h.stop();
});

for (const affinity of [{}, { 'test.typing-fixture': 1 }])
test('typed keys keep their order and reach the editor through the default command ' + JSON.stringify(affinity), async t => {
  const { h, doc, type, log } = await setup(t, { 'extensions.experimental.affinity': affinity });
  type('i');
  type('a');
  type('b');
  // The extension reads the second key while the editor still types the first.
  const first = await h.next('editorCommand');
  const keys = ['i', 'a', 'b'].map(text => ['type', { text }]);
  assert.deepEqual(await log(), keys);
  assert.deepEqual([first.command, first.args, first.path], ['default:type', { text: 'a' }, doc.path]);
  h.result({ requestId: first.requestId });
  const second = await h.next('editorCommand');
  assert.deepEqual([second.command, second.args], ['default:type', { text: 'b' }]);
  h.result({ requestId: second.requestId });
  const events = [
    ['compositionStart', {}], ['type', { text: 'é' }], ['compositionEnd', {}],
    ['replacePreviousChar', { text: 'x', replaceCharCnt: 1 }],
    ['compositionType', { text: 'y', replacePrevCharCnt: 1, replaceNextCharCnt: 1, positionDelta: 0 }],
    ['paste', { text: 'p', pasteOnNewLine: false, multicursorText: null, mode: null }], ['cut', {}],
  ];
  type(...events);
  for (const [id, args] of events) {
    const event = await h.next('editorCommand');
    assert.deepEqual([event.command, event.args], ['default:' + id, args]);
    h.result({ requestId: event.requestId });
  }
  assert.deepEqual(await log(), events);
  await h.stop();
});

test('keys return to the editor when an extension stops reading them', async t => {
  const { h, type } = await setup(t);
  await h.next('typingOverrides');
  type('i');
  assert.deepEqual((await h.next('typingOverrides')).ids, ids);
  h.send({ type: 'command', id: 'typing.stop', args: [] });
  assert.deepEqual((await h.next('typingOverrides')).ids, []);
  // A key already on its way is typed by the editor.
  type('q');
  const event = await h.next('editorCommand');
  assert.deepEqual([event.command, event.args], ['type', { text: 'q' }]);
  h.result({ requestId: event.requestId });
  await h.stop();
});

