import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const pos = (character, line = 0) => ({ line, character });
const suffixes = ['loWorld()', 'pMe()'];

async function setup(t, text = 'hel', position = pos(3), settings) {
  const p = project(t);
  if (settings) {
    mkdirSync(resolve(p.root, '.vscode'));
    writeFileSync(resolve(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  }
  const h = await launch(t, p, resolve('test/inline-fixture'));
  const doc = { type: 'document', path: resolve(p.root, 'inline.js'), version: 1, languageId: 'javascript',
    explicitLanguage: true, active: true, dirty: true, anchor: position, activePosition: position, text };
  h.send(doc);
  assert.equal((await h.next('refreshInlineCompletions')).enabled, true);
  const complete = (session, automatic = true, file = doc) => h.send({
    type: 'inlineCompletions', path: file.path, session, version: file.version,
    position: file.activePosition, automatic,
  });
  async function items(session, automatic, file) {
    complete(session, automatic, file);
    const reply = await h.next('inlineCompletions');
    assert.equal(reply.session, session);
    return reply.items.map(i => i.text);
  }
  const shown = (session, index) => h.send({ type: 'shownInlineCompletion', session, index });
  const accept = (session, index) => h.send({ type: 'acceptInlineCompletion', session, index });
  const dismiss = (session, rejected = false) => h.send({ type: 'dismissInlineCompletions', session, rejected });
  const stats = () => {
    h.command('test.inlineStats');
    return h.message();
  };
  const update = (text, position) => h.send(Object.assign(doc, {
    text, version: doc.version + 1, anchor: position, activePosition: position,
  }));
  async function wait(session) {
    h.command('test.pauseInline');
    assert.equal(await h.message(), 'armed');
    complete(session);
    assert.equal(await h.message(), 'waiting');
  }
  return { h, doc, items, accept, shown, dismiss, update, stats, wait };
}

test('inline previews are suffixes, explicit and automatic requests report different trigger kinds', async t => {
  const { h, items, shown, dismiss, stats } = await setup(t);
  assert.deepEqual(await items(1), suffixes);
  shown(1, 0);
  shown(1, 0);
  shown(1, 1);
  dismiss(1, true);
  h.command('test.triggerInline');
  assert.equal((await h.next('inlineAction')).action, 'trigger');
  assert.deepEqual(await items(2, false), suffixes);
  const info = await stats();
  assert.deepEqual(info.calls, ['automatic', 'explicit']);
  assert.deepEqual(info.shown, ['helloWorld()', 'helpMe()']);
  assert.deepEqual(info.ended, ['Ignored', 'Rejected']);
  assert.deepEqual(info.released, ['NotTaken']);
  assert.equal(info.rejected, 1);
  assert.equal(info.accepted, 0);
  await h.stop();
});

test('inline commands retain typed arguments and run only after native acceptance', async t => {
  const { h, doc, items, shown, accept, update, stats } = await setup(t);
  await items(1);
  shown(1, 0);
  accept(1, 0);
  const refused = await h.next('inlineCompletionEdit');
  assert.equal((await stats()).accepted, 0);
  h.result(refused, null, false);
  await items(2);
  shown(2, 0);
  accept(2, 0);
  accept(2, 0);
  const edit = await h.next('inlineCompletionEdit');
  assert.equal(edit.path, doc.path);
  assert.equal(edit.version, 1);
  assert.equal(edit.session, 2);
  assert.equal(edit.text, 'helloWorld()');
  assert.deepEqual(edit.position, pos(12));
  assert.equal((await stats()).accepted, 0);
  update(edit.text, edit.position);
  h.result(edit);
  assert.equal((await h.next('message')).text, 'Inline accepted helloWorld()');
  const info = await stats();
  assert.equal(info.accepted, 1);
  await h.stop();
});

test('inline snippet stops use UTF-16 and normalized LF offsets, multiline edits preserve CRLF', async t => {
  const { h, items, accept, update } = await setup(t, '🐈\r\nsnip\r\n', pos(4, 1));
  assert.deepEqual(await items(1), ['pet(value)']);
  accept(1, 0);
  const snippet = await h.next('inlineCompletionEdit');
  assert.equal(snippet.text, '🐈\r\nsnippet(value)\r\n');
  assert.deepEqual(snippet.position, pos(14, 1));
  assert.deepEqual(snippet.tabstops, [{ index: 1, start: 11, end: 16 }, { index: 0, start: 17, end: 17 }]);
  h.result(snippet);
  update('🐈\r\nmulti\r\n', pos(5, 1));
  assert.deepEqual(await items(2), ['ple {\n  run();\n}']);
  accept(2, 0);
  const multi = await h.next('inlineCompletionEdit');
  assert.equal(multi.text, '🐈\r\nmultiple {\r\n  run();\r\n}\r\n');
  assert.deepEqual(multi.position, pos(1, 3));
  h.result(multi);
  await h.stop();
});

test('inline filtering never removes a suffix, splits a surrogate, or shows duplicate and oversized ghosts', async t => {
  const { h, doc, items, accept, update } = await setup(t, 'hel!');
  assert.deepEqual(await items(1), ['lo']);
  accept(1, 0);
  const edit = await h.next('inlineCompletionEdit');
  assert.equal(edit.text, 'hello!');
  assert.deepEqual(edit.position, pos(5));
  h.result(edit);
  update('🐈bad', pos(5));
  assert.deepEqual(await items(2), ['ly']);
  update('many', pos(4));
  assert.deepEqual(await items(3), Array.from({ length: 20 }, (_, i) => String(i)));
  update('hel', pos(3));
  h.send({ ...doc, path: resolve(doc.path, '../other.js') });
  assert.deepEqual(await items(4, true, { ...doc, path: resolve(doc.path, '../other.js') }), []);
  await h.stop();
});

test('inline acceptance rejects stale sessions, invalid indexes, changed selections and moved editors', async t => {
  const { h, doc, items, accept, dismiss, update } = await setup(t);
  await items(1);
  dismiss(1);
  accept(1, 0);
  await items(2);
  h.send({ type: 'selection', path: doc.path, anchor: pos(0), activePosition: pos(3) });
  accept(2, 0);
  assert.deepEqual(await items(3), []);
  h.send({ type: 'selection', path: doc.path, anchor: pos(3), activePosition: pos(3) });
  await items(4);
  h.send({ type: 'blur' });
  accept(4, 0);
  update('hel', pos(3));
  await items(5);
  update('hel', pos(3));
  accept(5, 0);
  await items(6);
  dismiss(5);
  accept(6, 2);
  accept(6, '0');
  accept(6, 1);
  const result = await h.next('inlineCompletionEdit');
  assert.equal(result.session, 6);
  assert.equal(result.text, 'helpMe()');
  assert.deepEqual(result.position, pos(8));
  h.result(result);
  await h.stop();
});

test('inline provider cancellation releases late references after dismissal, supersession, edits and change events', async t => {
  const { h, items, wait, dismiss, update, stats } = await setup(t);
  await wait(1);
  dismiss(1);
  assert.equal(await h.message(), 'cancelled');
  await wait(2);
  assert.deepEqual(await items(3), suffixes);
  assert.equal(await h.message(), 'cancelled');
  await wait(4);
  update('hel', pos(3));
  assert.equal(await h.message(), 'cancelled');
  await wait(5);
  h.command('test.changeInline');
  assert.equal((await h.next('refreshInlineCompletions')).enabled, true);
  assert.equal(await h.message(), 'cancelled');
  assert.deepEqual(await items(6), suffixes);
  assert.equal((await stats()).released.filter(reason => reason === 'TokenCancellation').length, 5);
  h.command('test.removeInline');
  assert.equal((await h.next('refreshInlineCompletions')).enabled, false);
  assert.deepEqual(await items(7), []);
  await h.stop();
});

test('per-language inline settings disable automatic requests and preserve manual triggers', async t => {
  const { h, items, stats } = await setup(t, 'hel', pos(3), { '[javascript]': { 'editor.inlineSuggest.enabled': false } });
  assert.deepEqual(await items(1), []);
  assert.deepEqual(await items(2, false), suffixes);
  assert.deepEqual((await stats()).calls, ['explicit']);
  await h.stop();
});
