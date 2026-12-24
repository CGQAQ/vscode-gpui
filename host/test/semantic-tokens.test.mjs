import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const sample = 'const value = scale(42);\n';
const full = ['string', 'comment'];
const ranged = ['parameter', 'function'];
const data = [0, 6, 5, 0, 1, 0, 8, 5, 1, 0];
const changed = [0, 6, 5, 1, 1, 0, 8, 5, 0, 0];
const empty = { legend: [], data: [] };
// How the usual theme shows these types.
const looks = { '@tm/0/#A5D6FF': 'string', '@tm/0/#8B949E': 'comment', '@tm/0/#FFA657': 'parameter', '@tm/0/#D2A8FF': 'function' };
/** The tokens with the numbers of the extension. */
function plain({ legend, data }) {
  const types = legend.map(name => looks[name] ?? name);
  const own = types.length ? full.includes(types[0]) ? full : ranged : [];
  return { legend: own, data: data.map((value, i) => i % 5 === 3 ? own.indexOf(types[value]) : value) };
}
const pos = (line, character) => ({ line, character });

async function setup(t, text = sample, settings) {
  const p = project(t);
  if (settings) {
    mkdirSync(resolve(p.root, '.vscode'));
    writeFileSync(resolve(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  }
  const h = await launch(t, p, resolve('test/semantic-fixture'));
  const doc = { type: 'document', path: resolve(p.root, 'tokens.js'), version: 1, text,
    active: true, dirty: true, languageId: 'javascript', explicitLanguage: true };
  h.send(doc);
  const refresh = async () => (await h.next('refreshSemanticTokens')).enabled;
  assert.equal(await refresh(), true); // built-in grammars
  assert.equal(await refresh(), true); // theme
  assert.equal(await refresh(), true); // document provider
  assert.equal(await refresh(), true); // range provider
  let newest;
  const request = (session, file = doc, start = pos(0, 0), end = pos(1, 0)) => {
    newest = { type: 'semanticTokens', session, path: file.path, version: file.version, start, end };
    h.send(newest);
  };
  const result = async (session, file = doc) => {
    assert.equal(newest.session, session);
    // A change drops a request without an answer. The window asks again then,
    // and only the answer to its newest request counts.
    const dropped = new Set();
    for (;;) {
      const reply = await h.next('semanticTokens', 'refreshSemanticTokens');
      if (reply.type !== 'semanticTokens') {
        dropped.add(newest.session);
        h.send(newest = { ...newest, session: newest.session + 100 });
      } else if (!dropped.has(reply.session)) {
        assert.equal(reply.session, newest.session);
        assert.equal(reply.path, file.path);
        assert.equal(reply.version, file.version);
        return plain(reply);
      }
    }
  };
  const wait = async session => {
    h.command('test.pauseSemanticTokens');
    assert.equal(await h.message(), 'armed');
    request(session);
    assert.equal(await h.message(), 'waiting');
  };
  return { h, doc, request, result, wait, refresh };
}

test('semantic tokens prefer document providers, refresh on events and fall back to range providers', async t => {
  const { h, doc, request, result, refresh } = await setup(t);
  request(1);
  assert.deepEqual(await result(1), { legend: full, data });
  h.command('test.changeSemanticTokens');
  assert.equal(await refresh(), true);
  request(2);
  assert.deepEqual(await result(2), { legend: full, data: changed });
  h.command('test.removeFullTokens');
  assert.equal(await refresh(), true);
  request(3, doc, pos(0, 14), pos(0, 19));
  assert.deepEqual(await result(3), { legend: ranged, data: [0, 14, 5, 0, 0] });
  h.command('test.changeRangeSemanticTokens');
  assert.equal(await refresh(), true);
  request(4);
  assert.deepEqual(await result(4), { legend: ranged, data });
  h.command('test.removeSemanticTokens');
  await refresh();
  request(5);
  assert.deepEqual(await result(5), empty);
  h.command('test.semanticApi');
  assert.deepEqual(await h.message(), {});
  await h.stop();
});

test('semantic commands preserve typed legends, optional ranges, tokens and modifiers', async t => {
  const { h, refresh } = await setup(t);
  h.command('test.semanticApi');
  const expected = {
    Document: { typed: true, types: full, modifiers: ['readonly'], data },
    DocumentRange: { typed: true, types: ranged, modifiers: ['declaration'], data: [0, 14, 5, 1, 0] },
    optional: ranged,
  };
  assert.deepEqual(await h.message(), expected);
  h.command('test.removeFullTokens');
  await refresh();
  h.command('test.semanticApi');
  assert.deepEqual(await h.message(), { ...expected, Document: { ...expected.DocumentRange, data } });
  await h.stop();
});

test('native semantic token filtering preserves UTF-16 deltas across invalid spans and CRLF', async t => {
  const { h, doc, request, result } = await setup(t, '🐈abc\r\nxyz');
  request(1, doc, pos(0, 0), pos(1, 3));
  assert.deepEqual(await result(1), { legend: full, data: [0, 2, 2, 1, 1, 0, 2, 1, 0, 0, 1, 1, 2, 1, 0] });
  request(2, doc, pos(0, 1), pos(1, 3));
  assert.deepEqual(await result(2), empty);
  request(3, doc, pos(1, 0), pos(1, 3));
  assert.deepEqual(await result(3), { legend: full, data: [1, 1, 2, 1, 0] });
  request(4, doc, pos(0, 0), pos(1, 4));
  assert.deepEqual(await result(4), empty);
  await h.stop();
});

test('semantic requests cancel on replacement, dismissal, edit and close while split files stay independent', async t => {
  const { h, doc, wait, request, result } = await setup(t);
  await wait(1);
  const other = { ...doc, path: resolve(doc.path, '..', 'other', 'tokens.js'), active: false };
  h.send(other);
  request(2, other);
  assert.deepEqual(await result(2, other), { legend: full, data });
  request(3);
  assert.equal(await h.message(), 'cancelled');
  assert.deepEqual(await result(3), { legend: full, data });
  await wait(4);
  h.send({ type: 'dismissSemanticTokens', session: 4 });
  assert.equal(await h.message(), 'cancelled');
  await wait(5);
  h.send(Object.assign(doc, { version: 2, text: sample + '\n' }));
  assert.equal(await h.message(), 'cancelled');
  await wait(6);
  h.send({ type: 'close', path: doc.path });
  assert.equal(await h.message(), 'cancelled');
  request(7, other);
  assert.deepEqual(await result(7, other), { legend: full, data });
  await h.stop();
});

test('semantic provider changes cancel obsolete work and ignore stale requests', async t => {
  const { h, doc, wait, request, result, refresh } = await setup(t);
  await wait(1);
  h.command('test.changeSemanticTokens');
  assert.equal(await refresh(), true);
  assert.equal(await h.message(), 'cancelled');
  const stale = { ...doc, version: 0 };
  request(2, stale);
  assert.deepEqual(await result(2, stale), empty);
  request(3);
  assert.deepEqual(await result(3), { legend: full, data: changed });
  await h.stop();
});

test('language-specific semantic highlighting settings preserve public API access', async t => {
  const { h, request, result } = await setup(t, sample, {
    'editor.semanticHighlighting.enabled': true,
    '[javascript]': { 'editor.semanticHighlighting.enabled': false },
  });
  request(1);
  assert.deepEqual(await result(1), empty);
  h.command('test.semanticApi');
  assert.deepEqual((await h.message()).Document.data, data);
  await h.stop();
});

test('native semantic tokens bound large responses at a complete tuple', async t => {
  const { h, doc, request, result } = await setup(t, 'many' + 'x'.repeat(100_001));
  request(1, doc, pos(0, 0), pos(0, doc.text.length));
  const tokens = await result(1);
  assert.equal(tokens.data.length, 100_000 * 5);
  assert.deepEqual(tokens.data.slice(-5), [0, 1, 1, 1, 0]);
  await h.stop();
});
