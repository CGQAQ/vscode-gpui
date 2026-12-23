import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

// The language has snippets of its own too.
const others = result => labels({ items: result.items.filter(item => item.kind !== 'Snippet') });
const labels = result => result.items.map(item => item.label.label ?? item.label);
const position = { line: 1, character: 3 };
const fixture = resolve('test/completion-api-fixture');

async function setup(t, ...extra) {
  const p = project(t);
  const h = await launch(t, p, fixture, ...extra);
  const doc = { type: 'document', path: p.path, version: 1, text: '// 🐈\r\nfoobar', languageId: 'javascript',
    active: true, explicitLanguage: true, dirty: true, anchor: position, activePosition: position };
  h.send(doc);
  async function query(options = {}) {
    h.send({ type: 'command', id: 'test.completionApi', args: [options] });
    return h.message();
  }
  return { h, doc, query };
}

test('Public completion query returns typed items, both default ranges and original snippet templates', async t => {
  const { h, query } = await setup(t);
  const result = await query();
  assert.equal(result.list, true);
  assert.equal(result.incomplete, true);
  assert.deepEqual(result.invocation, ['Invoke', null, 1, 3]);
  assert.deepEqual(result.resolved, []);
  assert.equal(result.executed, 0);
  assert.deepEqual(labels(result), ['alpha', 'beta', 'zeta', 'pair']);
  const [alpha, beta, zeta, pair] = result.items;
  assert.deepEqual(alpha, {
    label: { label: 'alpha', description: 'fixture' }, kind: 'Function', snippet: true, text: 'call(${1:x})$0',
    range: [[1, 0, 1, 3], [1, 0, 1, 6]], filterText: 'findMe', sortText: '01', preselect: true, deprecated: true,
    commit: ['.', '('], keepWhitespace: true, command: 'test.afterApiItem',
  });
  assert.equal(beta.kind, 'Property');
  assert.equal(beta.edit, undefined);
  assert.deepEqual(zeta.range, [1, 0, 1, 3]);
  assert.equal(zeta.edit, 'z');
  assert.deepEqual(zeta.additional, [[true, [0, 0, 0, 0], 'eager']]);
  assert.equal(pair.kind, 'Snippet');
  assert.equal(pair.text, '(${1:left}, ${2:right})$0');
  await h.stop();
});

test('Trigger context reaches unregistered characters and resolution counts globally sorted entries', async t => {
  const { h, doc, query } = await setup(t);
  const first = await query({ trigger: '!', count: 1, run: true });
  assert.deepEqual(first.invocation, ['TriggerCharacter', '!', 1, 3]);
  assert.deepEqual(first.resolved, ['alpha']);
  assert.equal(first.items[0].detail, 'Resolved alpha');
  assert.equal(first.items[0].markdown, '**details**');
  assert.deepEqual(first.items[0].additional, [[true, [0, 0, 0, 0], 'lazy']]);
  assert.equal(first.executed, 1);
  assert.deepEqual(first.commandResult, [true, doc.path, 42]);
  // The second provider's beta has no resolver but still consumes one slot.
  assert.deepEqual((await query({ count: 2 })).resolved, ['alpha']);
  assert.deepEqual((await query({ count: 99 })).resolved.sort(), ['alpha', 'pair', 'zeta']);
  await h.stop();
});

test('Selection by language, pattern and priority falls through empty groups and clamps positions', async t => {
  const { h, doc, query } = await setup(t);
  h.send({ ...doc, text: 'fallback', version: 2, anchor: { line: 0, character: 0 }, activePosition: { line: 0, character: 0 } });
  const empty = await query({ at: [100, 100] });
  assert.deepEqual(empty.invocation, ['Invoke', null, 0, 8]);
  // Words of the open files are in the group of the providers for all languages.
  assert.deepEqual(labels(empty), ['fallback']);
  assert.equal(empty.incomplete, false);
  h.send({ ...doc, path: resolve(doc.path, '../other.js'), active: false });
  const other = await query({ name: 'other.js' });
  assert.equal(other.invocation, undefined);
  assert.deepEqual(others(other), ['fallback', 'fallback', 'foobar', '🐈']);
  // The word at the cursor is no suggestion, and the other file has another language.
  h.send({ ...doc, version: 3, languageId: 'plaintext' });
  assert.deepEqual(labels(await query()), ['fallback', '🐈']);
  await h.stop();
});

test('Programmatic queries combine declarative snippets and extension results without opening a picker', async t => {
  const { h, doc, query } = await setup(t, resolve('../examples/javascript-snippets'));
  h.send({ ...doc, text: '🐈 logp', version: 2, anchor: { line: 0, character: 7 }, activePosition: { line: 0, character: 7 } });
  const result = await query();
  const snippet = result.items.find(item => item.label.label === 'logpair');
  assert.equal(snippet.label.description, 'Log a named value');
  assert.equal(snippet.kind, 'Snippet');
  assert.equal(snippet.snippet, true);
  assert.equal(snippet.text, 'console.log("${1:value}", $1);$0');
  assert.deepEqual(snippet.range, [[0, 3, 0, 7], [0, 3, 0, 10]]);
  assert.ok(!labels(await query({ trigger: '.' })).includes('logpair'));
  await h.stop();
});

test('Provider queries and delayed cache release leave an existing native session usable', async t => {
  const { h, doc, query } = await setup(t);
  h.send({ type: 'complete', path: doc.path, version: 1, position, anchor: position, session: 7 });
  const { items } = await h.next('completions');
  const { id } = items.find(item => item.label === 'alpha');
  await query({ count: 1, run: true });
  h.send({ type: 'acceptCompletion', session: 7, id, version: 1, position });
  const edit = await h.next('completionEdit');
  assert.equal(edit.session, 7);
  assert.equal(edit.text, 'lazy// 🐈\r\ncall(x)bar');
  h.result(edit, undefined, false);
  await h.stop();
});

test('an unopened file is read without an editor and preserves the active editor session', async t => {
  const { h, doc } = await setup(t);
  h.send({ type: 'complete', path: doc.path, version: 1, position, anchor: position, session: 8 });
  const { items } = await h.next('completions');
  const { id } = items.find(item => item.label === 'beta');
  writeFileSync(resolve(doc.path, '../background.js'), doc.text);
  h.send({ type: 'command', id: 'test.completionApi', args: [{ name: 'background.js', at: [0, 0] }] });
  assert.deepEqual(others(await h.message()), ['fallback', 'foobar', '🐈']);
  assert.ok(!h.pendingTypes().includes('open'));
  h.send({ type: 'acceptCompletion', session: 8, id, version: 1, position });
  const edit = await h.next('completionEdit');
  assert.equal(edit.session, 8);
  assert.equal(edit.path, doc.path);
  h.result(edit, undefined, false);
  await h.stop();
});
