import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const at = (line, character) => ({ line, character });
const code = 'let one = 1;\nlet two = one;\nuse(two);\n';

async function setup(t, settings = {}) {
  const p = project(t);
  mkdirSync(resolve(p.root, '.vscode'));
  writeFileSync(resolve(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  const h = await launch(t, p, resolve('test/inline-edits-fixture'));
  const doc = {
    type: 'document', path: resolve(p.root, 'edits.js'), version: 0, languageId: 'javascript',
    explicitLanguage: true, active: true, dirty: true, anchor: at(0, 0), activePosition: at(0, 0), text: '',
  };
  h.send(doc);
  assert.equal((await h.next('refreshInlineCompletions')).enabled, true);
  let session = 0;
  const write = (text, position = at(0, 0)) =>
    h.send(Object.assign(doc, { text, version: doc.version + 1, anchor: position, activePosition: position }));
  return {
    h, doc, write,
    async ask(wish, position = at(0, 0), more = {}, text = code) {
      write(text + '// ' + JSON.stringify(wish), position);
      h.send({ type: 'inlineCompletions', path: doc.path, session: ++session, version: doc.version, position, automatic: true, ghost: true, only: null, follows: false, ...more });
      const reply = await h.next('inlineCompletions');
      assert.equal(reply.session, session);
      return reply;
    },
    accept: (other = false) => h.send({ type: 'acceptInlineCompletion', session, index: 0, other }),
    stats: () => (h.command('test.editStats'), h.message()),
  };
}

test('a change elsewhere is shown by what it does', async t => {
  const { h, ask } = await setup(t);
  const look = async (wish, position) => (await ask(wish, position)).change;
  const word = await look({ edit: [1, 4, 1, 7], text: 'second' });
  assert.deepEqual([word.look, word.target], ['words', [at(1, 4), at(1, 7)]]);
  assert.deepEqual(word.words, [{ range: [at(1, 4), at(1, 7)], text: 'second' }]);
  assert.deepEqual([word.start, word.count, word.lines], [1, 1, ['let second = one;']]);
  // New letters stand in the line, unless the cursor is behind them.
  const added = await look({ edit: [2, 0, 2, 9], text: 'use(two, one);' });
  assert.deepEqual([added.look, added.added, added.target[0]], ['inline', ', one', at(2, 7)]);
  assert.equal((await look({ edit: [2, 0, 2, 9], text: 'use(two, one);' }, at(2, 9))).look, 'lines');
  const below = await look({ edit: [1, 14, 1, 14], text: '\nlet three = two;' });
  assert.deepEqual([below.look, below.lines], ['below', ['let two = one;', 'let three = two;']]);
  assert.equal((await look({ edit: [1, 0, 2, 0], text: '' })).look, 'cut');
  const lines = await look({ edit: [1, 0, 2, 9], text: 'const all = [one];\nfor (const a of all) use(a);' });
  assert.deepEqual([lines.look, lines.start, lines.count], ['wide', 1, 2]);
  assert.deepEqual((await look({ jump: [2, 4] })), { look: 'jump', target: [at(2, 4), at(2, 4)] });
  // Nothing that changes, and nothing outside of the text.
  assert.equal(await look({ edit: [1, 0, 1, 3], text: 'let' }), undefined);
  assert.equal(await look({ edit: [80, 0, 81, 3], text: 'let' }), undefined);
  await h.stop();
});

test('an accepted change replaces its text, runs its command and asks for the next one', async t => {
  const { h, doc, ask, accept, write, stats } = await setup(t);
  await ask({ edit: [1, 4, 1, 7], text: 'second' }, at(0, 3), {}, code.replaceAll('\n', '\r\n'));
  accept();
  const edit = await h.next('inlineCompletionEdit');
  assert.ok(edit.text.startsWith('let one = 1;\nlet second = one;\nuse(two);\n'));
  assert.deepEqual([edit.version, edit.position], [doc.version, at(1, 10)]);
  assert.equal((await stats()).commands, 0);
  write(edit.text, edit.position);
  h.result(edit);
  let next;
  do next = await h.next('refreshInlineCompletions'); while (!next.follows);
  const { ended, commands } = await stats();
  assert.deepEqual([ended, commands], [['Accepted'], 1]);
  await h.stop();
});

test('news that come together with Tab do not cost the change', async t => {
  const { h, ask, accept, stats } = await setup(t);
  const news = async command => {
    h.command(command);
    return h.next('refreshInlineCompletions');
  };
  // The host drops an old question, but what is shown may have been accepted.
  for (const command of ['test.editsChanged', 'test.editsSetting']) {
    await ask({ edit: [1, 4, 1, 7], text: 'second' });
    assert.equal((await news(command)).enabled, true);
    accept();
    const edit = await h.next('inlineCompletionEdit');
    assert.match(edit.text, /^let second = one;$/m);
    h.result(edit, null, false);
  }
  await ask({ jump: [2, 4] });
  await news('test.editsChanged');
  h.send({ type: 'jumpedInlineCompletion', session: 3 });
  assert.equal((await h.next('refreshInlineCompletions')).follows, true);
  assert.deepEqual((await stats()).ended, ['Ignored', 'Ignored', 'Accepted']);
  await h.stop();
});

test('the app hears when nothing is left to accept', async t => {
  const { h, ask, accept, write } = await setup(t);
  await ask({ edit: [1, 4, 1, 7], text: 'second' });
  write('let one;');
  accept();
  assert.equal((await h.next('dismissInlinePreview')).session, 1);
  await h.stop();
});

test('text at the cursor comes first, and a provider with news asks for changes only', async t => {
  const { h, doc, ask, stats } = await setup(t, { 'editor.inlineSuggest.triggerCommandOnProviderChange': true });
  const both = { ghost: 'more', edit: [1, 4, 1, 7], text: 'second' };
  const first = await ask(both, at(0, 12));
  assert.deepEqual([first.items, first.change], [[{ text: 'more' }], undefined]);
  // There is no room for text within a line.
  assert.equal((await ask(both, at(0, 3), { ghost: false })).change.look, 'words');
  h.command('test.editsChanged');
  let news;
  do news = await h.next('refreshInlineCompletions'); while (!news.only);
  assert.equal(news.only, 'edits');
  const only = await ask(both, at(0, 12), { only: 'edits' });
  assert.deepEqual([only.items, only.change.look], [[], 'words']);
  assert.deepEqual((await stats()).asked, [1, 1, 1]);
  assert.equal(doc.version, 3);
  await h.stop();
});

test('a change in another file goes on when that file is open', async t => {
  const { h, doc, ask, stats } = await setup(t);
  const path = resolve(doc.path, '../other.js');
  const text = '// Other.\r\nlet two = 2;\r\n';
  writeFileSync(path, text);
  const wish = { edit: [1, 4, 1, 7], text: 'second', file: 'other.js' };
  const { change } = await ask(wish);
  assert.deepEqual([change.look, change.target], ['jump', [at(1, 4), at(1, 7)]]);
  assert.deepEqual(change.lines, ['let second = 2;']);
  assert.deepEqual(change.file, { path, language: 'javascript', text: text.replaceAll('\r\n', '\n') });
  // The address of the file itself changes nothing.
  assert.equal((await ask({ ...wish, file: 'edits.js' })).change.look, 'words');
  assert.equal((await ask({ ...wish, file: 'gone.js' })).change, undefined);

  const other = { ...doc, path, version: 0, text, dirty: false };
  /** Tab, and what the app does then. The other file can have a new text. */
  const go = async (session, text) => {
    h.send({ type: 'shownInlineCompletion', session, index: 0 });
    h.send({ type: 'jumpedInlineCompletion', session });
    const open = await h.next('open');
    assert.equal(open.path, path);
    h.send({ ...doc, active: false });
    Object.assign(other, { text, version: other.version + 1 });
    h.send(other);
    h.result(open, null);
    const { moved, follows } = await h.next('refreshInlineCompletions');
    assert.deepEqual([moved, follows], [session, true]);
    h.send({ type: 'inlineCompletions', path, session: session + 100, version: other.version, position: at(0, 0), automatic: true, ghost: true, only: null, follows, moved });
    return (await h.next('inlineCompletions')).change;
  };
  await ask(wish);
  const arrived = await go(4, text);
  assert.deepEqual([arrived.look, arrived.arrives, arrived.file], ['words', true, undefined]);
  h.send({ type: 'shownInlineCompletion', session: 104, index: 0 });
  h.send({ type: 'acceptInlineCompletion', session: 104, index: 0, other: false });
  const edit = await h.next('inlineCompletionEdit');
  assert.deepEqual([edit.path, edit.text.replaceAll('\r\n', '\n')], [path, '// Other.\nlet second = 2;\n']);
  h.result(edit, null);
  assert.equal((await h.next('refreshInlineCompletions')).follows, true);
  const { shown, ended, commands } = await stats();
  // It was shown once, although two editors had it.
  assert.deepEqual([shown, ended.at(-1), commands], [1, 'Accepted', 1]);

  // Another text there means that the change doesn't fit any more.
  Object.assign(doc, { active: true });
  await ask(wish);
  assert.equal(await go(5, '// New.\r\n' + text), undefined);
  await h.stop();
});

test('lines stay where they are if the setting says so', async t => {
  const { h, ask } = await setup(t, { 'editor.inlineSuggest.edits.allowCodeShifting': 'never' });
  // New letters have no room, so the whole word stands below the line.
  const { change } = await ask({ edit: [2, 0, 2, 9], text: 'use(two, one);' });
  assert.deepEqual([change.look, change.words], ['words', [{ range: [at(2, 0), at(2, 9)], text: 'use(two, one);' }]]);
  // It would cover the line of the cursor.
  assert.equal((await ask({ edit: [1, 4, 1, 7], text: 'second' }, at(2, 0))).change.look, 'beside');
  await h.stop();
});

test('a new name can change everywhere', async t => {
  const { h, ask, accept, stats } = await setup(t);
  const { change } = await ask({ edit: [1, 4, 1, 7], text: 'second', rename: true });
  assert.deepEqual([change.other, change.look], ['Rename', 'words']);
  accept(true);
  const edit = await h.next('edit');
  assert.ok(edit.text.startsWith('let one = 1;\nlet second = one;\nuse(second);\n'));
  h.result(edit);
  let next;
  do next = await h.next('refreshInlineCompletions'); while (!next.follows);
  assert.deepEqual((await stats()).names, [['two', 'second']]);
  await h.stop();
});
