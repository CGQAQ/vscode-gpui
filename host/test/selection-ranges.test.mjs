import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

const sample = '/*🐈*/ wrap(value);\n';
const pos = (character, line = 0) => ({ line, character });
const span = (a, b, line = 0) => ({ start: pos(a), end: pos(b, line) });
const expected = [span(12, 17), span(11, 18), span(7, 18), span(0, 19), span(0, 0, 1)];

async function setup(t, text = sample, column = 14, name = 'select.js', settings) {
  const p = project(t);
  if (settings) {
    mkdirSync(join(p.root, '.vscode'));
    writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify(settings));
  }
  const h = await launch(t, p, resolve('test/selection-range-fixture'));
  const doc = {
    type: 'document', path: resolve(p.root, name), text, version: 1, languageId: 'javascript',
    explicitLanguage: true, active: true, dirty: true, anchor: pos(column), activePosition: pos(column),
  };
  h.send(doc);
  const request = (session, more) => h.send({
    type: 'selectionRanges', session, path: doc.path, version: doc.version, position: doc.activePosition, ...more,
  });
  async function result(session) {
    const reply = await h.next('selectionRanges');
    assert.equal(reply.path, doc.path);
    assert.equal(reply.version, doc.version);
    assert.equal(reply.session, session);
    assert.deepEqual(reply.position, doc.activePosition);
    return reply.items;
  }
  async function wait(session) {
    h.command('test.pauseRanges');
    assert.equal(await h.message(), 'armed');
    request(session);
    assert.equal(await h.message(), 'waiting');
  }
  return { h, doc, request, result, wait };
}

test('smart selection merges provider ranges, skipping duplicates, crossings and split surrogates', async t => {
  const { h, request, result } = await setup(t);
  h.command('test.expandSelection');
  assert.equal((await h.next('smartSelect')).shrink, false);
  h.command('test.shrinkSelection');
  assert.equal((await h.next('smartSelect')).shrink, true);
  request(1);
  assert.deepEqual(await result(1), expected);
  await h.stop();
});

test('public selection range queries return typed parent chains for multiple positions during a native request', async t => {
  const { h, wait } = await setup(t, sample.replace('\n', '\r\n'));
  await wait(1);
  h.command('test.selectionRangeApi');
  const describe = ({ start, end }) => [true, start.line, start.character, end.line, end.character];
  assert.deepEqual(await h.message(), [
    expected.map(describe),
    [span(7, 11), ...expected.slice(2)].map(describe),
  ]);
  h.send({ type: 'dismissSelectionRanges', session: 1 });
  assert.equal(await h.message(), 'cancelled');
  await h.stop();
});

test('unmatched selectors retain subword, word, line and document ranges with CRLF', async t => {
  const { h, request, result } = await setup(t, '  helloWorld   \r\nnext', 9, 'other.js');
  request(1);
  assert.deepEqual(await result(1), [span(7, 12), span(2, 12), span(0, 15), span(0, 4, 1)]);
  await h.stop();
});

test('brackets count without a provider, and words are those of the language', async t => {
  const known = { word: [2, 6], brackets: [span(2, 9), span(1, 10)].map(({ start, end }) => [start, end]) };
  const text = ' (a-bc, d) e';
  const { h, request, result } = await setup(t, text, 5, 'other.js');
  request(1, known);
  assert.deepEqual(await result(1), [span(4, 6), span(2, 6), span(2, 9), span(1, 10), span(0, 12)]);
  // Each cursor has what is around it.
  request(2, { ...known, others: [{ position: pos(8), word: [8, 9], brackets: known.brackets }, { position: pos(12) }] });
  const { items, others } = await h.next('selectionRanges');
  assert.deepEqual(items.length, 5);
  assert.deepEqual(others, [[span(8, 9), span(2, 9), span(1, 10), span(0, 12)], [span(11, 12), span(0, 12)]]);
  await h.stop();
  // The provider for this file gives other ranges.
  const other = await setup(t);
  other.request(1, { brackets: [[pos(1), pos(16)]] });
  assert.deepEqual(await other.result(1), expected);
  await other.h.stop();
});

test('settings leave out parts of words and whole lines, but the public API gives all ranges', async t => {
  const settings = on => ({ '[javascript]': {
    'editor.smartSelect.selectSubwords': on, 'editor.smartSelect.selectLeadingAndTrailingWhitespace': on,
  } });
  const text = '  helloWorld   \nnext';
  const all = [span(7, 12), span(2, 12), span(0, 15), span(0, 4, 1)];
  const describe = ({ start, end }) => [true, start.line, start.character, end.line, end.character];
  for (const [on, expected] of [[true, all], [false, [all[1], all[3]]]]) {
    const { h, request, result } = await setup(t, text, 9, 'other.js', settings(on));
    request(1);
    assert.deepEqual(await result(1), expected);
    h.command('test.selectionRangeApi');
    assert.deepEqual((await h.message())[1], all.map(describe));
    await h.stop();
  }
});

test('an empty file has no expansion but its public API result is still typed', async t => {
  const { h, request, result } = await setup(t, '', 0, 'other.js');
  request(1);
  assert.deepEqual(await result(1), []);
  h.command('test.selectionRangeApi');
  assert.deepEqual(await h.message(), [[[true, 0, 0, 0, 0]]]);
  await h.stop();
});

test('caret movement, edits, supersession and provider disposal cancel only affected queries', async t => {
  const { h, doc, wait, request, result } = await setup(t);
  await wait(1);
  request(2);
  h.send({ type: 'dismissSelectionRanges', session: 1 });
  assert.equal(await h.message(), 'cancelled');
  assert.deepEqual(await result(2), expected);
  await wait(3);
  h.send({ type: 'selection', path: doc.path, anchor: pos(13), activePosition: pos(13) });
  assert.equal(await h.message(), 'cancelled');
  h.send(doc);
  await wait(4);
  h.send(Object.assign(doc, { version: 2, text: sample + '\n' }));
  assert.equal(await h.message(), 'cancelled');
  await wait(5);
  h.command('test.removeRanges');
  assert.equal(await h.message(), 'cancelled');
  assert.deepEqual(await result(5), [span(12, 17), span(10, 17), span(7, 18), span(0, 19), span(0, 0, 2)]);
  await h.stop();
});

test('the native depth limit retains the final whole-file selection', async t => {
  const { h, request, result } = await setup(t, '.'.repeat(280), 0);
  request(1);
  const items = await result(1);
  assert.equal(items.length, 256);
  assert.deepEqual(items[0], span(0, 1));
  assert.deepEqual(items.at(-1), span(0, 280));
  await h.stop();
});
