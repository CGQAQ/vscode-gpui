import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

const pos = (line, character) => ({ line, character });
const hit = (kind, line, from, to) => ({ kind, start: pos(line, from), end: pos(line, to) });
const primaryHits = [hit(3, 0, 4, 9), hit(2, 1, 0, 5)];
const peerHits = [hit(2, 0, 7, 12), hit(2, 0, 16, 21)];
const singleHits = [hit(1, 0, 4, 9)];
const ref = ({ path, version }) => ({ path, version });
const peerResult = (doc, items = peerHits) => ({ ...ref(doc), items });
const multiFile = { 'editor.occurrencesHighlight': 'multiFile' };

async function setup(t, settings = multiFile) {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  const h = await launch(t, p, 'test/multi-highlight-fixture');
  const doc = (name, version, text, languageId = 'javascript') => ({
    type: 'document', path: join(p.root, name), version, text, languageId,
    active: false, dirty: true, explicitLanguage: true,
  });
  const primary = { ...doc('multi-main.js', 7, 'let count = 1;\r\ncount++;\r\n'),
    active: true, anchor: pos(0, 5), activePosition: pos(0, 5) };
  const peer = doc('multi-peer.js', 11, '/*🐈*/ count += count;\n');
  function layout(docs, extra = []) {
    const tabs = docs.map(({ path }) => ({ id: basename(path), path, kind: 'text', title: basename(path) })).concat(extra);
    h.send({ type: 'tabs', tabs, active: 0, groups: tabs.map((_, i) => ({ id: i + 1, active: i, indices: [i] })) });
  }
  h.send(peer);
  h.send(primary);
  layout([primary, peer]);
  for (let i = 0; i < 2; i++) assert.equal((await h.next('highlightProviders')).enabled, true);
  const run = (name, ...args) => h.send({ type: 'command', id: 'test.multi.' + name, args });
  const inspect = () => { run('inspect'); return h.message(); };
  const mode = async value => { run('mode', value); assert.equal(await h.message(), value); };
  const request = (session, others = [ref(peer)], occurrencesHighlight) => h.send({
    type: 'documentHighlights', session, ...ref(primary), position: primary.activePosition, others, occurrencesHighlight,
  });
  const result = async session => {
    const reply = await h.next('documentHighlights');
    assert.equal(reply.session, session);
    assert.equal(reply.path, primary.path);
    assert.equal(reply.version, primary.version);
    assert.deepEqual(reply.position, primary.activePosition);
    return reply;
  };
  const wait = async session => {
    run('pause');
    assert.equal(await h.message(), 'armed');
    request(session);
    assert.equal(await h.message(), 'waiting');
  };
  return { h, primary, peer, doc, layout, run, inspect, mode, request, result, wait };
}

test('multi-file providers receive real split editor documents and return independently sorted UTF-16 ranges', async t => {
  const { h, primary, peer, doc, layout, inspect, mode, request, result } = await setup(t);
  const hidden = doc('multi-hidden.js', 4, 'count');
  const unrelated = doc('unmatched.js', 3, 'count');
  const otherLanguage = doc('multi-other.js', 2, 'count', 'plaintext');
  for (const d of [hidden, unrelated, otherLanguage]) h.send(d);
  const comparison = doc('multi-compare.js', 5, 'count');
  const modified = fileUri(comparison.path);
  h.send({ type: 'diffDocument', tabId: 'diff', modified, version: comparison.version, text: comparison.text });
  layout([primary, peer, unrelated, otherLanguage], [
    { kind: 'diff', title: 'Comparison', id: 'diff', original: 'test:base', modified, diffVersion: comparison.version },
  ]);
  await mode('invalid');
  request(1, [null, {}, ref(primary), ref(unrelated), ref(otherLanguage), ref(comparison),
    { path: peer.path, version: '11' }, ref(peer), ref(peer), { path: peer.path + '.missing', version: 1 }]);
  const reply = await result(1);
  assert.deepEqual(reply.items, primaryHits);
  assert.deepEqual(reply.others, [peerResult(peer)]);
  assert.deepEqual(await inspect(), [{
    primary: [primary.path, 7, true], at: [0, 5], others: [[peer.path, 11, true, true]],
  }]);
  assert.ok(!h.pendingTypes().includes('open'));
  await h.stop();
});

test('selector filtering is per peer and stale versions stay out of the request', async t => {
  const { h, primary, peer, doc, layout, request, result, inspect } = await setup(t);
  const empty = doc('multi-empty.js', 1, 'nothing here');
  const unmatched = doc('unrelated.js', 9, 'count');
  const stale = doc('multi-stale.js', 6, 'count');
  for (const d of [empty, unmatched, stale]) h.send(d);
  layout([primary, peer, empty, unmatched, stale]);
  request(1, [ref(empty), ref(unmatched), { path: stale.path, version: 5 }, ref(peer)]);
  assert.deepEqual((await result(1)).others, [peerResult(empty, []), peerResult(peer)]);
  assert.deepEqual((await inspect())[0].others, [[empty.path, 1, true, true], [peer.path, 11, true, true]]);
  request(2, [ref(unmatched)]);
  const filtered = await result(2);
  assert.deepEqual(filtered.items, primaryHits);
  assert.deepEqual(filtered.others, []);
  assert.deepEqual((await inspect())[0].others, []);
  request(3, []);
  assert.deepEqual((await result(3)).items, singleHits);
  assert.deepEqual(await inspect(), ['single']);
  await h.stop();
});

test('inactive, stale and moved primary requests reach neither provider', async t => {
  const { h, primary, peer, inspect } = await setup(t);
  const event = { type: 'documentHighlights', ...ref(primary), position: primary.activePosition, others: [ref(peer)] };
  for (const [session, change] of [
    [1, { version: primary.version - 1 }],
    [2, { position: pos(1, 3) }],
    [3, { ...ref(peer), position: pos(0, 0), others: [ref(primary)] }],
  ]) {
    h.send({ ...event, session, ...change });
    const reply = await h.next('documentHighlights');
    assert.equal(reply.session, session);
    assert.deepEqual(reply.items, []);
    assert.equal(reply.others, undefined);
  }
  assert.deepEqual(await inspect(), []);
  await h.stop();
});

test('multi providers stop on an empty answer and decline to the next score or the single-file provider', async t => {
  const settings = { 'editor.occurrencesHighlight': 'off',
    '[javascript]': { ...multiFile, 'editor.occurrencesHighlightFromAllProviders': true } };
  const { h, peer, run, inspect, mode, request, result } = await setup(t, settings);
  await mode('decline');
  request(1);
  const single = await result(1);
  assert.deepEqual(single.items, singleHits);
  assert.equal(single.others, undefined);
  assert.equal((await inspect())[1], 'single');
  run('backup');
  assert.equal((await h.next('highlightProviders')).enabled, true);
  request(2);
  const fallback = await result(2);
  assert.deepEqual(fallback.items, [hit(1, 0, 0, 3)]);
  assert.deepEqual(fallback.others, [peerResult(peer, [hit(1, 0, 0, 2)])]);
  assert.equal((await inspect())[1], 'backup');
  await mode('empty');
  request(3);
  const empty = await result(3);
  assert.deepEqual(empty.items, []);
  assert.deepEqual(empty.others, [peerResult(peer, [])]);
  assert.equal((await inspect()).length, 1);
  await h.stop();
});

for (const [setting, expected] of [['default', singleHits], ['off', []], ['multiFile', primaryHits]]) {
  test('editor occurrences ' + setting + ' leaves vscode.executeDocumentHighlights single-file', async t => {
    const settings = setting === 'default' ? {} : { 'editor.occurrencesHighlight': setting };
    const { h, peer, run, request, result, inspect } = await setup(t, settings);
    request(1);
    const reply = await result(1);
    assert.deepEqual(reply.items, expected);
    assert.deepEqual(reply.others, setting === 'multiFile' ? [peerResult(peer)] : undefined);
    if (setting === 'off') assert.deepEqual(await inspect(), []);
    if (setting === 'default') {
      request(2, [ref(peer)], 'multiFile');
      assert.deepEqual((await result(2)).others, [peerResult(peer)]);
    }
    run('api');
    assert.deepEqual(await h.message(), [[true, 0, 4]]);
    assert.equal((await inspect()).at(-1), 'single');
    await h.stop();
  });
}

test('a valid native mode overrides scoped settings and invalid modes fall back to them', async t => {
  const { h, peer, request, result, inspect } = await setup(t, {
    'editor.occurrencesHighlight': 'off', '[javascript]': multiFile,
  });
  for (const [session, mode, items] of [
    [1, 'off', []],
    [2, 'singleFile', singleHits],
    [3, 'multiFile', primaryHits],
    [4, 'unknown', primaryHits],
    [5, undefined, primaryHits],
  ]) {
    request(session, [ref(peer)], mode);
    const reply = await result(session);
    assert.deepEqual(reply.items, items);
    assert.deepEqual(reply.others, items === primaryHits ? [peerResult(peer)] : undefined);
  }
  const calls = await inspect();
  assert.equal(calls.length, 4);
  assert.equal(calls[0], 'single');
  await h.stop();
});

test('cancellation reaches multi providers for peer edits and closure, selection, dismissal and supersession', async t => {
  const { h, peer, primary, request, result, wait } = await setup(t);
  await wait(1);
  h.send(Object.assign(peer, { version: 12, text: 'count();' }));
  assert.equal(await h.message(), 'cancelled');
  await wait(2);
  primary.anchor = primary.activePosition = pos(1, 3);
  h.send({ type: 'selection', path: primary.path, anchor: primary.anchor, activePosition: primary.activePosition });
  assert.equal(await h.message(), 'cancelled');
  await wait(3);
  h.send({ type: 'dismissDocumentHighlights', session: 3 });
  assert.equal(await h.message(), 'cancelled');
  await wait(4);
  request(5);
  h.send({ type: 'dismissDocumentHighlights', session: 4 });
  assert.equal(await h.message(), 'cancelled');
  assert.deepEqual((await result(5)).others, [peerResult(peer, [hit(2, 0, 0, 5)])]);
  await wait(6);
  h.send({ type: 'close', path: peer.path });
  assert.equal(await h.message(), 'cancelled');
  request(7);
  assert.deepEqual((await result(7)).items, singleHits);
  await h.stop();
});

test('a multi-only registration stays enabled and unregistering cancels its last request', async t => {
  const { h, run, wait, request, result } = await setup(t);
  run('disposeSingle');
  assert.equal((await h.next('highlightProviders')).enabled, true);
  request(1);
  assert.deepEqual((await result(1)).items, primaryHits);
  await wait(2);
  run('dispose');
  assert.equal((await h.next('highlightProviders')).enabled, false);
  assert.equal(await h.message(), 'cancelled');
  request(3);
  assert.deepEqual((await result(3)).items, []);
  await h.stop();
});

test('one payload budget covers the active editor and every peer', async t => {
  const { h, peer, mode, request, result } = await setup(t);
  h.send(Object.assign(peer, { version: 12, text: 'x'.repeat(5100) }));
  await mode('large');
  request(1);
  const reply = await result(1);
  assert.deepEqual(reply.items, primaryHits);
  assert.equal(reply.others[0].items.length, 5000 - primaryHits.length);
  await h.stop();
});

test('oversized peer lists are bounded before reaching the extension', async t => {
  const { h, primary, doc, layout, inspect, request, result } = await setup(t);
  const peers = Array.from({ length: 65 }, (_, i) => doc('multi-' + i + '.js', i + 1, 'count'));
  for (const peer of peers) h.send(peer);
  layout([primary, ...peers]);
  request(1, peers.map(ref));
  assert.deepEqual((await result(1)).others.map(ref), peers.slice(0, 64).map(ref));
  assert.equal((await inspect())[0].others.length, 64);
  await h.stop();
});
