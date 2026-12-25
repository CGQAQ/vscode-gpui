import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

const sample = 'let count = 1;\n/*🐈*/ count += count;\n';
const pos = (line, character) => ({ line, character });
const hit = (kind, line, from, to) => ({ kind, start: pos(line, from), end: pos(line, to) });
const expected = [hit(3, 0, 4, 9), hit(3, 1, 7, 12), hit(2, 1, 16, 21)];
const api = [
  [true, true, 1, 1, 16, 21], [true, true, 2, 0, 4, 9], [true, true, 2, 1, 7, 12],
];

async function setup(t, { text = sample, name = 'highlights.js', settings, at = pos(0, 5) } = {}) {
  const p = project(t);
  if (settings) {
    mkdirSync(resolve(p.root, '.vscode'));
    writeFileSync(resolve(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  }
  const h = await launch(t, p, resolve('test/highlights-fixture'));
  const doc = {
    type: 'document', path: resolve(p.root, name), version: 1, text, languageId: 'javascript',
    explicitLanguage: true, active: true, dirty: true, anchor: at, activePosition: at,
  };
  h.send(doc);
  assert.equal((await h.next('highlightProviders')).enabled, true);
  const move = position => {
    doc.anchor = doc.activePosition = position;
    h.send({ type: 'selection', path: doc.path, anchor: position, activePosition: position });
  };
  const request = session => h.send({
    type: 'documentHighlights', session, path: doc.path, version: doc.version, position: doc.activePosition,
  });
  const result = async session => {
    const reply = await h.next('documentHighlights');
    assert.equal(reply.session, session);
    assert.equal(reply.path, doc.path);
    assert.equal(reply.version, doc.version);
    assert.deepEqual(reply.position, doc.activePosition);
    return reply.items;
  };
  const wait = async session => {
    h.command('test.waitHighlight');
    assert.equal(await h.message(), 'armed');
    request(session);
    assert.equal(await h.message(), 'waiting');
  };
  return { h, doc, request, result, move, wait };
}

test('native highlights sort UTF-16 ranges, distinguish reads and writes, and navigate via commands', async t => {
  const { h, request, result, move } = await setup(t, { text: sample.replaceAll('\n', '\r\n') });
  request(1);
  assert.deepEqual(await result(1), expected);
  move(pos(1, 17));
  request(2);
  assert.deepEqual(await result(2), expected);
  h.command('test.nextHighlight');
  assert.equal((await h.next('navigateHighlight')).previous, false);
  h.command('test.prevHighlight');
  assert.equal((await h.next('navigateHighlight')).previous, true);
  await h.stop();
});

test('API preserves typed highlights, original enum values and provider order independently of the editor', async t => {
  const { h, wait, request, result } = await setup(t);
  await wait(1);
  h.command('test.highlightsApi');
  assert.deepEqual(await h.message(), api);
  h.send({ type: 'dismissDocumentHighlights', session: 1 });
  assert.equal(await h.message(), 'cancelled');
  request(2);
  assert.deepEqual(await result(2), expected);
  await h.stop();
});

test('caret changes, superseding requests, document changes and unregistration cancel pending highlights', async t => {
  const { h, doc, request, result, wait, move } = await setup(t);
  await wait(1);
  move(pos(1, 8));
  assert.equal(await h.message(), 'cancelled');
  await wait(2);
  request(3);
  h.send({ type: 'dismissDocumentHighlights', session: 2 });
  assert.equal(await h.message(), 'cancelled');
  assert.deepEqual(await result(3), expected);
  await wait(4);
  h.send(Object.assign(doc, { version: 2, text: sample + '\n' }));
  assert.equal(await h.message(), 'cancelled');
  await wait(5);
  h.command('test.disposeHighlight');
  assert.equal((await h.next('highlightProviders')).enabled, false);
  assert.equal(await h.message(), 'cancelled');
  h.command('test.highlightsApi');
  assert.equal(await h.message(), null);
  await h.stop();
});

test('empty results stop the provider search while undefined permits fallback', async t => {
  const { h, move, request, result } = await setup(t);
  h.command('test.additionalHighlights');
  assert.equal(await h.message(), 'added');
  // The newest provider is asked first.
  request(1);
  assert.deepEqual(await result(1), [hit(1, 0, 0, 3), hit(1, 0, 4, 9)]);
  move(pos(0, 6));
  request(2);
  assert.deepEqual(await result(2), []);
  move(pos(1, 8));
  request(3);
  assert.deepEqual(await result(3), expected);
  await h.stop();
});

test('language-specific settings can merge providers and deduplicate by range', async t => {
  const settings = { '[javascript]': { 'editor.occurrencesHighlightFromAllProviders': true } };
  const { h, request, result } = await setup(t, { settings });
  h.command('test.additionalHighlights');
  assert.equal(await h.message(), 'added');
  request(1);
  assert.deepEqual(await result(1), [hit(1, 0, 0, 3), hit(1, 0, 4, 9), ...expected.slice(1)]);
  await h.stop();
});

test('turning off editor occurrences leaves public highlight queries available', async t => {
  const { h, request, result } = await setup(t, { settings: { 'editor.occurrencesHighlight': 'off' } });
  request(1);
  assert.deepEqual(await result(1), []);
  h.command('test.highlightsApi');
  assert.deepEqual(await h.message(), api);
  await h.stop();
});

test('selectors suppress unmatched files and no textual fallback runs', async t => {
  const { h, request, result } = await setup(t, { name: 'other.js' });
  request(1);
  assert.deepEqual(await result(1), []);
  h.command('test.highlightsApi');
  assert.equal(await h.message(), null);
  await h.stop();
});

test('filters empty, duplicate, out-of-bounds and split-surrogate highlights', async t => {
  const { h, request, result } = await setup(t, { text: '🐈abc', at: pos(0, 2) });
  request(1);
  assert.deepEqual(await result(1), [hit(1, 0, 2, 5)]);
  await h.stop();
});

test('native highlight payloads are bounded', async t => {
  const { h, request, result } = await setup(t, { text: 'many ' + 'a'.repeat(5100) });
  request(1);
  assert.equal((await result(1)).length, 5000);
  await h.stop();
});
