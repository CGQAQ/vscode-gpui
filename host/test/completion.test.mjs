import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

const pos = (line, character) => ({ line, character });
const fixture = resolve('test/completion-fixture');

async function setup(t, text = 'const value = ans', position = pos(0, 17), languageId = 'javascript') {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const doc = {
    type: 'document', path: languageId === 'plaintext' ? resolve(p.root, 'completion-protocol.txt') : p.path,
    version: 1, languageId, explicitLanguage: true, text, active: true,
    anchor: position, activePosition: position, dirty: false,
  };
  h.send(doc);
  const complete = (session, options) => h.send({
    type: 'complete', path: doc.path, version: doc.version, position: doc.activePosition, anchor: doc.anchor, session, ...options,
  });
  const typed = character => ({ trigger: 'character', character });
  let last = [];
  async function list(session, options) {
    complete(session, options);
    const result = await h.next('completions');
    assert.equal(result.session, session);
    assert.equal(result.path, doc.path);
    assert.equal(result.version, doc.version);
    last = result.items;
    return result;
  }
  async function items(session, options) { return (await list(session, options)).items; }
  return {
    h, doc, complete, items, list, typed,
    accept: (session, label = last[0].label, options) => h.send({
      type: 'acceptCompletion', session, id: last.find(item => item.label === label).id, version: doc.version,
      position: doc.activePosition, anchor: doc.anchor, ...options,
    }),
    dismiss: session => h.send({ type: 'dismissCompletion', session }),
    stats: () => { h.command('test.completionStats'); return h.message(); },
    message: async () => (await h.told()).text,
  };
}

test('Automatic punctuation selects only registered providers with the exact trigger context', async t => {
  const { h, doc, items, list, typed, accept } = await setup(t, 'math.', pos(0, 5));
  assert.deepEqual(await items(1, typed('.')), [{ id: 1, label: 'answer', detail: 'Member of math', kind: 9, start: 5, asked: 5 }]);
  accept(1);
  const edit = await h.next('completionEdit');
  assert.equal(edit.text, 'math.answer');
  assert.deepEqual(edit.position, pos(0, 11));
  h.result(edit, undefined, false);
  h.send(Object.assign(doc, { text: 'math;', version: 2 }));
  // Nobody waits for a semicolon, so an open list stays as it is.
  assert.deepEqual(await list(2, typed(';')), {
    type: 'completions', session: 2, path: doc.path, version: 2, none: true, items: [],
  });
  assert.deepEqual(await items(3), [{ ...imported, id: 2, start: 5, asked: 5 }]);
  await h.stop();
});

const imported = { label: 'answer', detail: 'Auto import from ./answer', kind: 1, insert: 'answer()$0', snippet: true, more: true };

test('An accepted entry makes room for itself after more was typed and still adds its import', async t => {
  const { h, doc, items, accept } = await setup(t, 'anTAIL', pos(0, 2));
  assert.deepEqual(await items(1), [{ ...imported, id: 1, start: 0, asked: 2, replace: 6 }]);
  // The closing bracket came with the opening one.
  h.send(Object.assign(doc, { text: 'ans()TAIL', version: 2, anchor: pos(0, 4), activePosition: pos(0, 4) }));
  accept(1);
  const typed = await h.next('completionEdit');
  assert.equal(typed.text, 'import { answer } from "./answer";\nanswer()TAIL');
  h.result(typed, undefined, false);
  h.send(Object.assign(doc, { text: 'ans', version: 3, anchor: pos(0, 3), activePosition: pos(0, 3) }));
  await items(2);
  accept(2);
  const edit = await h.next('completionEdit');
  assert.equal(edit.text, 'import { answer } from "./answer";\nanswer()');
  assert.deepEqual(edit.position, pos(1, 8));
  h.result(edit);
  assert.equal((await h.next('announce')).text, "Accepting 'answer' made 1 additional edit");
  await h.stop();
});

test('Entries of one group come in the order of their sort text and say which text they fit', async t => {
  const { h, items, accept } = await setup(t, 'rank\r\n🐈oldans', pos(1, 8), 'plaintext');
  const found = await items(1);
  assert.deepEqual(found.map(item => item.label), ['ansIgnored', 'fuzzy', 'first', 'fourth', 'second', 'third']);
  assert.deepEqual(found.map(item => item.filter), ['unrelated', 'addNewSection', 'answer', 'answer', 'answer', 'answer']);
  assert.ok(found.every(item => item.start === 5 && item.asked === 8));
  accept(1, 'first');
  const edit = await h.next('completionEdit');
  assert.equal(edit.text, 'resolved\r\nrank\r\n🐈oldfirst');
  assert.deepEqual(edit.position, pos(2, 10));
  h.result(edit, undefined, false);
  await h.stop();
});

test('A newer automatic request cancels pending provider work and replaces its session', async t => {
  const { h, complete, items, accept, message } = await setup(t, 'wait', pos(0, 4), 'plaintext');
  complete(1);
  assert.equal(await message(), 'Waiting provider');
  assert.deepEqual(await items(2), [{ id: 1, label: 'waiting', kind: 9, start: 0, asked: 4, more: true }]);
  assert.equal(await message(), 'Cancelled provider');
  accept(2);
  const edit = await h.next('completionEdit');
  assert.equal(edit.session, 2);
  assert.equal(edit.text, 'waiting');
  h.result(edit, undefined, false);
  await h.stop();
});

test('Other plaintext documents still use the workbench provider alone', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture, resolve('../examples/workbench-extension'));
  const path = resolve(p.root, 'notes.txt');
  const position = pos(0, 4);
  h.send({ type: 'document', path, version: 1, languageId: 'plaintext', active: true, text: 'abc ',
    anchor: position, activePosition: position, dirty: false });
  h.send({ type: 'complete', path, version: 1, position, anchor: position, session: 1 });
  const { items } = await h.next('completions');
  assert.deepEqual(items.map(item => item.label), ['FIXME', 'NOTE', 'TODO']);
  h.send({ type: 'acceptCompletion', session: 1, id: items[2].id, version: 1, position, anchor: position });
  const edit = await h.next('completionEdit');
  assert.equal(edit.text, 'abc TODO: ');
  h.result(edit, undefined, false);
  await h.stop();
});

test('Selection resolves a single import and runs its cached command only after the native edit succeeds', async t => {
  const { h, doc, items, accept, stats, message } = await setup(t);
  h.command('test.triggerCompletion');
  await h.next('triggerSuggest');
  assert.deepEqual(await items(1), [{ ...imported, id: 1, start: 14, asked: 17 }]);
  assert.deepEqual(await stats(), { resolved: 0, accepted: 0 });
  accept(1);
  accept(1);
  const request = await h.next('completionEdit');
  assert.equal(request.session, 1);
  assert.equal(request.path, doc.path);
  assert.equal(request.version, 1);
  assert.equal(request.text, 'import { answer } from "./answer";\nconst value = answer()');
  assert.deepEqual(request.position, pos(1, 22));
  assert.deepEqual(await stats(), { resolved: 1, accepted: 0 });
  h.send({ ...doc, text: request.text, version: 2, dirty: true, anchor: request.position, activePosition: request.position });
  h.result(request);
  assert.equal(await message(), 'Completion accepted answer');
  await h.next('triggerSuggest');
  assert.deepEqual(await stats(), { resolved: 1, accepted: 1 });
  await h.stop();
});

test('Dismissed lists and lists of another text or place cannot apply an edit', async t => {
  const { h, doc, items, accept, dismiss, stats } = await setup(t);
  await items(1);
  dismiss(1);
  accept(1);
  await items(2);
  // The editor accepts at a place that the host does not know yet.
  accept(2, undefined, { position: pos(0, 2), anchor: pos(0, 2) });
  await items(3);
  accept(3, undefined, { version: 7 });
  await items(4);
  h.send({ type: 'blur' });
  h.send(doc);
  accept(4);
  await items(5);
  const old = (await items(6))[0].id - 1;
  dismiss(5);
  accept(6, undefined, { id: old });
  assert.deepEqual(await stats(), { resolved: 0, accepted: 0 });
  accept(6);
  const request = await h.next('completionEdit');
  assert.equal(request.session, 6);
  h.result(request, undefined, false);
  accept(6);
  await items(7);
  assert.deepEqual(await stats(), { resolved: 1, accepted: 0 });
  await h.stop();
});

test('Eager edits preserve CRLF, count UTF-16 units and place the caret before later changes', async t => {
  const { h, items, accept } = await setup(t, '🐈\r\n🐈abc\r\ntail', pos(1, 5), 'plaintext');
  await items(1);
  accept(1, 'snippet');
  const request = await h.next('completionEdit');
  assert.equal(request.text, 'before\r\n\r\n🐈start\r\nend\r\nafter\r\ntail');
  assert.deepEqual(request.position, pos(3, 3));
  h.result(request, undefined, false);
  await h.stop();
});

test('Reject overlapping, surrogate-splitting and out-of-bounds edits as a whole', async t => {
  const { h, items, accept } = await setup(t, '🐈\nabc\ntail', pos(1, 3), 'plaintext');
  const cases = [['overlap', /Overlapping/], ['split', /UTF-16/], ['outside', /UTF-16/]];
  for (const [session, [label, error]] of cases.entries()) {
    await items(session);
    accept(session, label);
    assert.match((await h.next('error')).text, error);
  }
  await items(4);
  accept(4, 'snippet');
  const request = await h.next('completionEdit');
  assert.equal(request.session, 4);
  h.result(request, undefined, false);
  await h.stop(/Error: (Overlapping or invalid completion edits|Invalid UTF-16 completion position)/g);
});

test('Cancellation reaches both upstream calls and a later request is bounded', async t => {
  const { h, doc, items, accept, dismiss, message, complete } = await setup(t, 'wait', pos(0, 4), 'plaintext');
  complete(1);
  assert.equal(await message(), 'Waiting provider');
  dismiss(1);
  assert.equal(await message(), 'Cancelled provider');
  h.send(Object.assign(doc, { text: 'abcd', version: 2 }));
  await items(2);
  accept(2, 'delayed');
  assert.equal(await message(), 'Waiting resolve');
  h.send(Object.assign(doc, { text: 'many', version: 3 }));
  assert.equal(await message(), 'Cancelled resolve');
  const bounded = await items(3);
  assert.equal(bounded.length, 10_000);
  // Letters after this one need the entries that were left out.
  assert.ok(bounded.every(item => item.incomplete));
  dismiss(3);
  await h.stop();
});

test('an entry with an empty range keeps the word in front of it', async t => {
  const { h, items, accept } = await setup(t, 'suffix\nfoo', pos(1, 3), 'plaintext');
  assert.deepEqual((await items(1)).map(i => [i.label, i.start]), [['()', 3], ['fooBar', 0]]);
  accept(1, '()');
  const edit = await h.next('completionEdit');
  assert.equal(edit.text, 'suffix\nfoo()');
  h.result(edit);
  await h.stop();
});
