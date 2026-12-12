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
  const complete = session => h.send({
    type: 'complete', path: doc.path, version: doc.version, position: doc.activePosition, anchor: doc.anchor, session,
  });
  async function items(session) {
    complete(session);
    const result = await h.next('completions');
    assert.equal(result.session, session);
    assert.equal(result.path, doc.path);
    assert.equal(result.version, doc.version);
    return result.items;
  }
  return {
    h, doc, complete, items,
    accept: (session, index = 0) => h.send({ type: 'acceptCompletion', session, index }),
    dismiss: session => h.send({ type: 'dismissCompletion', session }),
    stats: () => { h.command('test.completionStats'); return h.message(); },
    message: async () => (await h.next('message')).text,
  };
}

test('Other plaintext documents still use the workbench provider alone', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture, resolve('../examples/workbench-extension'));
  const path = resolve(p.root, 'notes.txt');
  const position = pos(0, 4);
  h.send({ type: 'document', path, version: 1, languageId: 'plaintext', active: true, text: 'abc ',
    anchor: position, activePosition: position, dirty: false });
  h.send({ type: 'complete', path, version: 1, position, anchor: position, session: 1 });
  assert.deepEqual((await h.next('completions')).items.map(item => item.label), ['TODO', 'NOTE', 'FIXME']);
  h.send({ type: 'acceptCompletion', session: 1, index: 0 });
  const edit = await h.next('completionEdit');
  assert.equal(edit.text, 'abc TODO: ');
  h.result(edit, undefined, false);
  await h.stop();
});

test('Selection resolves a single import and runs its cached command only after the native edit succeeds', async t => {
  const { h, doc, items, accept, stats, message } = await setup(t);
  h.command('test.triggerCompletion');
  await h.next('triggerSuggest');
  assert.deepEqual(await items(1), [{ label: 'answer', detail: 'Auto import from ./answer' }]);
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

test('Dismissed, superseded and stale sessions cannot apply an edit even if the selection returns', async t => {
  const { h, doc, items, accept, dismiss, stats } = await setup(t);
  await items(1);
  dismiss(1);
  accept(1);
  await items(2);
  const move = position => h.send({ type: 'selection', path: doc.path, anchor: position, activePosition: position });
  move(pos(0, 0));
  move(doc.anchor);
  accept(2);
  await items(3);
  h.send({ type: 'blur' });
  h.send(doc);
  accept(3);
  await items(4);
  h.send(Object.assign(doc, { version: 2, text: doc.text + ';' }));
  accept(4);
  await items(5);
  await items(6);
  dismiss(5);
  accept(5);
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
  assert.equal((await items(1))[0].label, 'snippet');
  accept(1);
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
    const choices = await items(session);
    accept(session, choices.findIndex(item => item.label === label));
    assert.match((await h.next('error')).text, error);
  }
  await items(4);
  accept(4);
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
  const choices = await items(2);
  accept(2, choices.findIndex(item => item.label === 'delayed'));
  assert.equal(await message(), 'Waiting resolve');
  h.send(Object.assign(doc, { text: 'many', version: 3 }));
  assert.equal(await message(), 'Cancelled resolve');
  const bounded = await items(3);
  assert.equal(bounded.length, 2000);
  assert.equal(bounded.at(-1).label, '1999');
  dismiss(3);
  await h.stop();
});
