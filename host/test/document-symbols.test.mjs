import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

const sample = 'class Animal {\n  /*🐈*/ speak() {}\n}\nconst answer = 42;';
const pos = (line, character) => ({ line, character });
const answer = { name: 'answer', kind: 12, start: pos(3, 6), end: pos(3, 12) };

async function setup(t, text = sample, name = 'symbols.js') {
  const p = project(t);
  const h = await launch(t, p, resolve('test/document-symbol-fixture'));
  const doc = { type: 'document', path: resolve(p.root, name), version: 1, text,
    active: true, dirty: true, languageId: 'javascript', explicitLanguage: true };
  h.send(doc);
  const request = session => h.send({ type: 'documentSymbols', path: doc.path, version: doc.version, session });
  const result = async session => {
    const reply = await h.next('documentSymbols');
    assert.equal(reply.session, session);
    assert.equal(reply.path, doc.path);
    assert.equal(reply.version, doc.version);
    return reply.items;
  };
  const wait = async session => {
    h.command('test.pauseSymbols');
    assert.equal(await h.message(), 'armed');
    request(session);
    assert.equal(await h.message(), 'waiting');
  };
  return { h, doc, request, result, wait };
}

test('Go to Symbol merges both provider formats and targets UTF-16 names in document order', async t => {
  const { h, request, result } = await setup(t);
  h.command('test.gotoSymbol');
  await h.next('gotoSymbol');
  request(1);
  assert.deepEqual(await result(1), [
    { name: 'Animal', detail: 'class Animal', kind: 4, start: pos(0, 6), end: pos(0, 12) },
    { name: 'speak', detail: 'speak()', container: 'Animal', kind: 5, start: pos(1, 9), end: pos(1, 14) },
    answer,
  ]);
  await h.stop();
});

test('Public symbol queries keep the original tree and full ranges during a pending native request', async t => {
  const { h, doc, wait } = await setup(t, sample.replaceAll('\n', '\r\n'));
  await wait(1);
  h.command('test.symbolApi');
  const base = { info: true, file: doc.path };
  assert.deepEqual(await h.message(), [
    { ...base, name: 'Animal', range: [0, 0, 2, 1], selection: [0, 6, 0, 12], children: [
      { ...base, name: 'speak', range: [1, 2, 1, 19], selection: [1, 9, 1, 14], children: [] },
    ] },
    { ...base, name: 'answer', range: [3, 6, 3, 12], selection: [3, 6, 3, 12], children: [] },
  ]);
  h.send({ type: 'dismissDocumentSymbols', session: 1 });
  assert.equal(await h.message(), 'cancelled');
  await h.stop();
});

test('Native symbols retain ancestry, sort out-of-order children and ignore split surrogates', async t => {
  const { h, request, result } = await setup(t, 'nested\n🐈abc');
  request(1);
  const items = await result(1);
  assert.deepEqual(items.map(item => item.name), ['root', 'parent', 'start', 'end']);
  assert.equal(items[2].container, 'root › parent');
  await h.stop();
});

test('Replacing, dismissing and invalidating a query cancels only that session', async t => {
  const { h, doc, wait, request, result } = await setup(t);
  await wait(1);
  request(2);
  h.send({ type: 'dismissDocumentSymbols', session: 1 });
  assert.equal(await h.message(), 'cancelled');
  assert.equal((await result(2)).length, 3);
  await wait(3);
  h.send(Object.assign(doc, { version: 2, text: sample + '\n' }));
  assert.equal(await h.message(), 'cancelled');
  await wait(4);
  h.send({ type: 'blur' });
  assert.equal(await h.message(), 'cancelled');
  h.send(doc);
  await wait(5);
  h.command('test.removeSymbols');
  assert.equal(await h.message(), 'cancelled');
  assert.deepEqual(await result(5), [answer]);
  await h.stop();
});

test('The fixture respects document selectors and empty API results', async t => {
  const { h, request, result } = await setup(t, sample, 'other.js');
  request(1);
  assert.deepEqual(await result(1), []);
  h.command('test.symbolApi');
  assert.equal(await h.message(), null);
  await h.stop();
});

test('Native symbols bound the number and length of entries', async t => {
  const { h, request, result } = await setup(t, 'many');
  request(1);
  const items = await result(1);
  assert.equal(items.length, 2000);
  assert.equal(items[0].name.length, 256);
  await h.stop();
});

test('sticky outlines survive focus changes and remain separate from Go to Symbol', async t => {
  const { h, doc, wait, result } = await setup(t);
  const observe = { type: 'stickyOutline', path: doc.path, version: 1, session: 12 };
  await wait(12);
  h.send(observe);
  const outline = await h.next('stickyOutline');
  assert.deepEqual(outline, { ...observe, ranges: [[0, 2]] });
  h.send({ type: 'blur' });
  assert.equal(await h.message(), 'cancelled');
  h.send({ ...observe, session: 13 });
  assert.deepEqual((await h.next('stickyOutline')).ranges, [[0, 2]]);
  h.send({ type: 'dismissStickyOutline', session: 12 });
  h.command('test.removeSymbols');
  const refreshed = await h.next('stickyOutline');
  assert.deepEqual(refreshed, { ...observe, session: 13, ranges: [] });
  h.send(doc);
  h.send({ ...observe, type: 'documentSymbols' });
  assert.deepEqual(await result(12), [answer]);
  await h.stop();
});

test('the Outline view gets every symbol with its depth and range', async t => {
  const { h, doc } = await setup(t);
  const observe = { type: 'outline', path: doc.path, version: 1, session: 3 };
  h.send(observe);
  const { items, ...event } = await h.next('outline');
  assert.deepEqual(event, observe);
  const animal = { depth: 0, name: 'Animal', kind: 4, detail: 'class Animal', body: [pos(0, 0), pos(2, 1)], start: pos(0, 6), end: pos(0, 12) };
  const speak = { depth: 1, name: 'speak', kind: 5, detail: 'speak()', body: [pos(1, 2), pos(1, 19)], start: pos(1, 9), end: pos(1, 14) };
  const own = { ...answer, depth: 0, body: [answer.start, answer.end] };
  const title = 'Document symbol provider test';
  // With several providers, each one has a row with its name.
  const row = (name, { start, body }) => ({ depth: 0, name, kind: 29, body, start, end: start });
  const inside = item => ({ ...item, depth: item.depth + 1 });
  assert.deepEqual(items.filter(item => item.kind === 29).toSorted((a, b) => a.name < b.name ? -1 : 1),
    [row(title, animal), row('Old answers', own)]);
  const rows = [[row('Old answers', own), inside(own)], [row(title, animal), inside(animal), inside(speak)]];
  assert.deepEqual(items, items[0].name === title ? rows.reverse().flat() : rows.flat());
  // An editor with the same session has its own observer.
  h.send({ ...observe, type: 'stickyOutline' });
  assert.deepEqual((await h.next('stickyOutline')).ranges, [[0, 2]]);
  h.command('test.removeSymbols');
  assert.deepEqual((await h.next('outline')).items, [own]);
  h.send({ type: 'dismissOutline' });
  h.send({ ...observe, version: 9 });
  h.send(observe);
  assert.equal((await h.next('outline')).items.length, 1);
  await h.stop();
});

test('breadcrumbs of each group get symbols beside the Outline view', async t => {
  const { h, doc } = await setup(t);
  const outline = { type: 'outline', path: doc.path, version: 1, session: 3 };
  const crumbs = { ...outline, type: 'crumbs' };
  h.send(outline);
  const { items } = await h.next('outline');
  h.send(crumbs);
  assert.deepEqual(await h.next('outline'), { ...outline, crumbs: true, items });
  h.send({ ...crumbs, session: 4 });
  assert.deepEqual(await h.next('outline'), { ...outline, crumbs: true, items, session: 4 });
  h.send({ type: 'dismissCrumbs', session: 3 });
  h.send({ type: 'dismissOutline' });
  h.command('test.removeSymbols');
  const { session, items: left } = await h.next('outline');
  assert.deepEqual([session, left.length], [4, 1]);
  await h.stop();
});

test('sticky outlines cancel on dismissal, edit and provider removal', async t => {
  const { h, doc } = await setup(t);
  for (const [session, change] of [
    [5, () => h.send({ type: 'dismissStickyOutline', session: 5 })],
    [6, () => h.send(Object.assign(doc, { version: 2, text: sample + '\n' }))],
    [7, () => h.command('test.removeSymbols')],
  ]) {
    h.command('test.pauseSymbols');
    assert.equal(await h.message(), 'armed');
    h.send({ type: 'stickyOutline', path: doc.path, version: doc.version, session });
    assert.equal(await h.message(), 'waiting');
    change();
    assert.equal(await h.message(), 'cancelled');
  }
  assert.deepEqual((await h.next('stickyOutline')).ranges, []);
  await h.stop();
});
