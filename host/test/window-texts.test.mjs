// The editor that is used is the active one, in whatever window it is. Others
// may ask about the same file.
import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

const pos = (line, character) => ({ line, character });

test('places are looked up in the file that is used now', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test/texts-fixture'));
  const doc = (name, text, active, version = 1) => {
    const path = resolve(p.root, name);
    h.send({ type: 'document', path, languageId: 'notes', text, version, active });
    return path;
  };
  const moved = doc('moved.notes', 'let one\nuse one\n', false);
  doc('front.notes', 'let two\n', true);
  // The extension runs from here on.
  h.command('texts.info');
  await h.message();
  const ask = (ask, version) =>
    h.send({ type: 'language', feature: 'definition', ask, path: moved, version, position: pos(1, 5) });
  // The user has gone on to another file, and comes back.
  ask(1, 1);
  doc('moved.notes', 'let one\nuse one\n', true, 2);
  ask(2, 2);
  const { ask: answered, links } = await h.next('lookup');
  assert.equal(answered, 2);
  assert.deepEqual(links.map(link => [link.targetUri, link.targetRange.start]), [[fileUri(moved), pos(0, 4)]]);
  await h.stop();
});

for (const [type, fixture, name, pause] of [
  ['inlayHints', 'inlay-fixture', 'inlays.js', 'test.pauseInlays'],
  ['semanticTokens', 'semantic-fixture', 'tokens.js', 'test.pauseSemanticTokens'],
]) test(`${type}: editors in different windows do not cancel each other`, async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test', fixture));
  const path = resolve(p.root, name);
  const text = 'const size = scale(42, "#ff6633");\n';
  h.send({ type: 'document', path, version: 1, text, active: true, dirty: true, languageId: 'javascript', explicitLanguage: true });
  const request = (session, view) =>
    h.send({ type, session, path, version: 1, start: pos(0, 0), end: pos(1, 0), view });
  const slow = async (session, view) => {
    h.command(pause);
    assert.equal(await h.message(), 'armed');
    request(session, view);
    assert.equal(await h.message(), 'waiting');
  };
  const answered = async session => assert.equal((await h.next(type)).session, session);
  // The first answer waits until the extension runs.
  request(0);
  await answered(0);
  // The main window waits while a second one gets its answer, and this one
  // waits while the main window asks again. A question that is given up says
  // so.
  await slow(1);
  request(2, 8);
  await answered(2);
  await slow(3, 8);
  request(4);
  assert.equal(await h.message(), 'cancelled');
  await answered(4);
  request(5, 8);
  assert.equal(await h.message(), 'cancelled');
  await answered(5);
  await h.stop();
});
