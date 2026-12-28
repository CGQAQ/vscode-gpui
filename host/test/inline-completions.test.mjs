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
  const accept = (session, index, partial) => h.send({ type: 'acceptInlineCompletion', session, index, partial });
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
  return { h, doc, complete, items, accept, shown, dismiss, update, stats, wait };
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

test('an extension learns about the selected suggestion and how much of its text came with it', async t => {
  const { h, doc, shown, stats } = await setup(t, '  hel\nother', pos(5));
  const ask = async session => {
    h.send({ type: 'inlineCompletions', path: doc.path, session, version: doc.version, position: doc.activePosition,
      automatic: true, selected: { start: 2, text: 'help' } });
    const { items, change } = await h.next('inlineCompletions');
    return [items.map(i => i.text), change];
  };
  assert.deepEqual(await ask(1), [['p(true)'], undefined]);
  shown(1, 0);
  h.send({ type: 'dismissInlineCompletions', session: 1, rejected: false, taken: 1 });
  const first = await stats();
  assert.deepEqual(first.selected, [0, 2, 0, 5, 'help']);
  assert.deepEqual(first.partial, [['help(true)', 'Suggest', 1]]);
  assert.deepEqual(first.ended, ['Ignored']);
  // Another suggestion was selected before the first one was accepted.
  await ask(2);
  shown(2, 0);
  h.send({ type: 'dismissInlineCompletions', session: 2, rejected: false });
  assert.equal((await stats()).partial.length, 1);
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

test('partial word acceptance preserves the original command until the final commit', async t => {
  const { h, items, shown, accept, update, stats } = await setup(t);
  await items(1);
  shown(1, 0);
  accept(1, 0, 'word');
  const first = await h.next('inlineCompletionEdit');
  assert.equal(first.text, 'helloWorld');
  assert.deepEqual(first.position, pos(10));
  assert.equal(first.remaining, '()');
  assert.deepEqual((await stats()).partial, []);
  update(first.text, first.position);
  h.result(first);
  shown(1, 0);
  const info = await stats();
  assert.deepEqual(info.partial, [['helloWorld()', 'Word', 10]]);
  assert.deepEqual(info.shown, ['helloWorld()']);
  assert.equal(info.accepted, 0);
  assert.deepEqual(info.released, []);
  accept(1, 1); // The alternate completion was discarded.
  accept(1, 0);
  const final = await h.next('inlineCompletionEdit');
  assert.equal(final.session, 1);
  assert.equal(final.version, 2);
  assert.equal(final.text, 'helloWorld()');
  assert.equal(final.remaining, undefined);
  update(final.text, final.position);
  h.result(final);
  assert.equal((await h.next('message')).text, 'Inline accepted helloWorld()');
  assert.equal((await stats()).accepted, 1);
  await h.stop();
});

test('partial completion reindexes the selected alternative and still supports explicit rejection', async t => {
  const { h, items, shown, accept, update, stats, dismiss } = await setup(t);
  await items(1);
  shown(1, 1);
  accept(1, 1, 'word');
  const edit = await h.next('inlineCompletionEdit');
  assert.equal(edit.text, 'helpMe');
  assert.equal(edit.remaining, '()');
  update(edit.text, edit.position);
  h.result(edit);
  shown(1, 0);
  dismiss(1, true);
  const info = await stats();
  assert.deepEqual(info.partial, [['helpMe()', 'Word', 6]]);
  assert.deepEqual(info.shown, ['helpMe()']);
  assert.equal(info.accepted, 0);
  assert.equal(info.rejected, 1);
  assert.deepEqual(info.ended, ['Ignored', 'Rejected']);
  assert.deepEqual(info.released, ['NotTaken']);
  await h.stop();
});

test('line acceptance preserves CRLF and reports cumulative normalized lengths through the final line', async t => {
  const { h, items, accept, update, stats } = await setup(t, '🐈\r\nmulti\r\n', pos(5, 1));
  h.command('test.inlineLine');
  assert.equal((await h.next('inlineAction')).action, 'acceptNextLine');
  await items(1, false);
  const suggestion = 'multiple {\n  run();\n}';
  for (const [version, length, position] of [[1, 11, pos(0, 2)], [2, 20, pos(0, 3)], [3, 21, pos(1, 3)]]) {
    accept(1, 0, 'line');
    const edit = await h.next('inlineCompletionEdit');
    assert.equal(edit.version, version);
    assert.equal(edit.text, '🐈\r\n' + suggestion.slice(0, length).replaceAll('\n', '\r\n') + '\r\n');
    assert.equal(edit.remaining, suggestion.slice(length) || undefined);
    assert.deepEqual(edit.position, position);
    update(edit.text, edit.position);
    h.result(edit);
  }
  const info = await stats();
  assert.deepEqual(info.partial, [[suggestion, 'Line', 11], [suggestion, 'Line', 20]]);
  assert.deepEqual(info.ended, ['Accepted']);
  await h.stop();
});

test('word acceptance separates punctuation, whitespace and UTF-16 words, snippets commit atomically', async t => {
  const { h, items, accept, update, stats } = await setup(t, 'punct', pos(5));
  await items(1);
  const suggestion = '.  [🐈] tail';
  for (const length of [3, 4, 6, 8, suggestion.length]) {
    accept(1, 0, 'word');
    const edit = await h.next('inlineCompletionEdit');
    assert.equal(edit.text, 'punct' + suggestion.slice(0, length));
    assert.equal(edit.remaining, suggestion.slice(length) || undefined);
    update(edit.text, edit.position);
    h.result(edit);
  }
  assert.deepEqual((await stats()).partial, [3, 4, 6, 8].map(n => [suggestion, 'Word', n]));
  update('snip', pos(4));
  await items(2);
  accept(2, 0, 'word');
  const snippet = await h.next('inlineCompletionEdit');
  assert.equal(snippet.text, 'snippet(value)');
  assert.equal(snippet.remaining, undefined);
  assert.equal(snippet.tabstops.length, 2);
  h.result(snippet);
  await h.stop();
});

test('failed or stale partial ACKs clear the preview without accepting or executing its command', async t => {
  const { h, items, accept, update, stats } = await setup(t);
  for (const session of [1, 2, 3, 4]) {
    await items(session);
    accept(session, 0, 'word');
    const edit = await h.next('inlineCompletionEdit');
    assert.equal(edit.session, session);
    if (session === 3) update(edit.text, pos(1));
    if (session === 4) update('unexpected', edit.position);
    h.result(edit, null, session !== 1);
    assert.equal((await h.next('dismissInlinePreview')).session, session);
    // Nothing is left, and the app hears that too.
    accept(session, 0);
    assert.equal((await h.next('dismissInlinePreview')).session, session);
    update('hel', pos(3));
  }
  const info = await stats();
  assert.equal(info.accepted, 0);
  assert.deepEqual(info.partial, []);
  assert.deepEqual(info.released, Array(4).fill('NotTaken'));
  await h.stop();
});

test('a suggestion waits for its delay unless somebody asks for it', async t => {
  const settings = { 'editor.inlineSuggest.minShowDelay': 400, '[javascript]': { 'editor.inlineSuggest.minShowDelay': 700 } };
  const { h, items } = await setup(t, 'hel', pos(3), settings);
  await items(1, false);
  const start = performance.now();
  assert.deepEqual(await items(2), suffixes);
  assert.ok(performance.now() - start >= 690);
  await h.stop();
});

test('the delay of suggestions has a limit and does not hold up commands', async t => {
  const { h, doc, items, complete, update } = await setup(t, 'hel', pos(3), { 'editor.inlineSuggest.minShowDelay': 1e9 });
  const start = performance.now();
  assert.deepEqual(await items(1, false), suffixes);
  complete(2);
  // Another text ends the wait.
  update('mode', pos(4));
  assert.deepEqual(await items(3, false, doc), [' first short']);
  assert.ok(performance.now() - start < 10_000);
  await h.stop();
});

test('per-language toolbar preferences are sent with the inline preview', async t => {
  const { h, complete } = await setup(t, 'hel', pos(3), {
    'editor.inlineSuggest.showToolbar': 'always',
    '[javascript]': { 'editor.inlineSuggest.showToolbar': 'never' },
  });
  complete(1);
  const preview = await h.next('inlineCompletions');
  assert.equal(preview.toolbar, 'never');
  assert.deepEqual(preview.items.map(i => i.text), suffixes);
  await h.stop();
});

test('extensions whose suggestions are not wanted are not asked', async t => {
  for (const [ids, expected] of [['other.one, GPUI.inline-test', []], ['gpui.inline', suffixes]]) {
    const { h, items } = await setup(t, 'hel', pos(3), {
      '[javascript]': { 'editor.inlineSuggest.experimental.suppressInlineSuggestions': ids },
    });
    assert.deepEqual(await items(1), expected);
    assert.deepEqual(await items(2, false), expected);
    await h.stop();
  }
});

test('model and provider option changes cancel obsolete requests and refresh the next inline suggestion', async t => {
  const { h, items, wait, stats } = await setup(t, 'mode', pos(4));
  assert.deepEqual(await items(1), [' first short']);
  await wait(2);
  h.command('test.changeInlineModel');
  assert.equal((await h.next('refreshInlineCompletions')).enabled, true);
  assert.equal(await h.message(), 'cancelled');
  assert.deepEqual(await items(3), [' second short']);
  await wait(4);
  h.command('test.changeInlineOptions');
  assert.equal((await h.next('refreshInlineCompletions')).enabled, true);
  assert.equal(await h.message(), 'cancelled');
  assert.deepEqual(await items(5), [' second long']);
  h.command('test.removeInline');
  assert.equal((await h.next('refreshInlineCompletions')).enabled, false);
  h.command('test.changeInlineModel');
  h.command('test.changeInlineOptions');
  await stats();
  assert.ok(!h.pendingTypes().includes('refreshInlineCompletions'));
  await h.stop();
});
