import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function fixture(t, text = 'slow') {
  const p = project(t);
  const h = await launch(t, p, resolve('test/rename-names-fixture'));
  const position = { line: 0, character: text.indexOf(' ') + 2 };
  const document = {
    type: 'document', path: p.path, version: 4, languageId: 'plaintext',
    text, dirty: true, active: true, activePosition: position,
  };
  h.send(document);
  const ask = () => h.send({ type: 'language', feature: 'renameSymbol', path: p.path, version: 4, position });
  ask();
  const prompt = await h.next('pick');
  const session = prompt.options.renameSession;
  assert.ok(session && prompt.options.busy);
  const invoke = (revision, value, cancel = false) =>
    h.send({ type: 'renameSuggestions', session, revision, value, cancel });
  return { h, document, prompt, session, invoke, ask };
}

test('automatic rename suggestions use the prepared UTF-16 range and explicit refresh merges tagged names', async t => {
  const { h, document, prompt, session, invoke } = await fixture(t, '😀 abc');
  assert.equal(prompt.initialValue, 'abc');
  assert.deepEqual(await h.message(), ['abc', 4, true, 3, 1]);
  const ai = { name: 'autoName', ai: true };
  assert.deepEqual(await h.next('renameSuggestions'), { type: 'renameSuggestions', session, revision: 0, names: [ai] });
  invoke(1, 'legacyName');
  assert.deepEqual(await h.message(), ['abc', 4, true, 3, 0]);
  assert.deepEqual(await h.next('renameSuggestions'), {
    type: 'renameSuggestions', session, revision: 1, names: [{ name: 'manualName', ai: false }, ai],
  });
  h.result(prompt, 'manualName');
  const edit = await h.next('edit');
  assert.deepEqual([edit.path, edit.version, edit.text], [document.path, 4, '😀 manualName']);
  h.result(edit, null);
  const { text } = await h.next('announce');
  assert.equal(text, "Successfully renamed 'abc' to 'manualName'. Summary: Made 1 text edit in one file");
  await h.stop();
});

test('stopping a provider preserves a typed name and ignores obsolete refreshes', async t => {
  const { h, prompt, document, invoke } = await fixture(t);
  assert.equal(await h.message(), 'pending');
  invoke(2, 'written', true);
  assert.equal(await h.message(), 'cancelled');
  invoke(1, 'wrong');
  invoke(3, 'written');
  const response = await h.next('renameSuggestions');
  assert.equal(response.revision, 3);
  assert.deepEqual(response.names.map(item => item.name).sort(), ['autoName', 'legacyName', 'manualName']);
  h.result(prompt, 'written');
  const edit = await h.next('edit');
  assert.deepEqual([edit.path, edit.version, edit.text], [document.path, 4, 'written']);
  h.result(edit, null);
  await h.stop();
});

test('dismissal, selection moves and document changes cancel pending rename work', async t => {
  const { h, prompt, document, ask } = await fixture(t);
  assert.equal(await h.message(), 'pending');
  h.result(prompt, null, false);
  assert.equal(await h.message(), 'cancelled');
  for (const changes of [{ activePosition: { line: 0, character: 2 } }, { version: 5, text: 'new' }]) {
    ask();
    const current = await h.next('pick');
    assert.equal(await h.message(), 'pending');
    h.send({ ...document, ...changes });
    assert.equal(await h.message(), 'cancelled');
    assert.equal((await h.next('dismissPick')).requestId, current.requestId);
    h.result(current, 'stale');
  }
  await h.stop();
});

test('changing the document after accepting a suggestion cancels the pending rename edits', async t => {
  const { h, prompt, document } = await fixture(t, 'word');
  await h.next('renameSuggestions');
  h.result(prompt, 'pauseEdits');
  assert.equal(await h.message(), 'edits requested');
  h.send({ ...document, version: 5, text: 'different' });
  assert.equal(await h.message(), 'edits cancelled');
  await h.stop();
});
