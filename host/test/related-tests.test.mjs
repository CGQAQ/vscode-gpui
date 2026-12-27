import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { fileUri, launch, project, testStates } from './helpers.mjs';

// Going from code to its tests and back, as the extension with the tests says.
async function start(t) {
  const p = project(t), code = join(p.root, 'code.js'), tests = join(p.root, 'code.test.js');
  writeFileSync(code, 'add\nsub\nnone\n');
  writeFileSync(tests, 'test add\ntest add again\ntest sub\n');
  const h = await launch(t, p, resolve('test/related-tests-fixture'));
  const until = testStates(h);
  h.send({ type: 'testing', op: 'open' });
  await until(s => s.relatesCode && s.relatesTests);
  // The provider gets the document of the place.
  const show = (path, text) => h.send({ type: 'document', path, version: 1, languageId: 'javascript', text, dirty: false,
    active: true, activePosition: { line: 0, character: 0 } });
  const related = (file, line, more) => h.send({ type: 'testing', op: 'related', args: [{ file, line, column: 1, code: false, peek: false, ...more }] });
  return { h, code, tests, show, related, until };
}
const lines = shown => shown.links.map(({ targetUri, targetSelectionRange }) => [targetUri, targetSelectionRange.start.line]);

test('the tests of a piece of code are places, and run at the cursor', async t => {
  const { h, code, tests, show, related, until } = await start(t);
  show(code, 'add\nsub\nnone\n');
  related(code, 1);
  const several = await h.next('showLocations');
  assert.deepEqual([several.path, several.position, several.related, several.multiple, several.peek],
    [code, { line: 0, character: 0 }, 'tests', 'peek', false]);
  assert.deepEqual(lines(several), [[fileUri(tests), 0], [fileUri(tests), 1]]);
  h.result(several, null);
  related(code, 2, { peek: true });
  const one = await h.next('showLocations');
  assert.deepEqual([lines(one), one.peek], [[[fileUri(tests), 2]], true]);
  h.result(one, null);
  related(code, 3);
  const none = await h.next('showLocations');
  assert.deepEqual([none.links, none.noResults], [[], 'No related tests found.']);
  h.result(none, null);
  h.send({ type: 'testing', op: 'run', args: [{ file: code, line: 2, column: 1 }] });
  const ran = await until(s => !s.running && s.historySize === 1);
  assert.match(ran.log, /ran sub/);
  assert.doesNotMatch(ran.log, /ran add/);
  await h.stop();
});

test('a test leads to its code', async t => {
  const { h, code, tests, show, related } = await start(t);
  show(tests, 'test add\ntest add again\ntest sub\n');
  related(tests, 3, { code: true });
  const place = await h.next('showLocations');
  assert.deepEqual([lines(place), place.related, place.noResults], [[[fileUri(code), 1]], 'code', 'No related code found.']);
  h.result(place, null);
  await h.stop();
});
