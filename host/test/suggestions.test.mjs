import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

const pos = (character, line = 0) => ({ line, character });
const labels = items => items.map(item => item.label);

async function setup(t, settings) {
  const p = project(t);
  if (settings) {
    mkdirSync(join(p.root, '.vscode'));
    writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  }
  const h = await launch(t, p, resolve('test/suggestion-fixture'));
  let version = 0, session = 0, doc, shown = [];
  function edit(text, position = pos(text.length), options = {}) {
    doc = {
      type: 'document', path: join(p.root, 'notes.txt'), version: ++version, languageId: 'plaintext', explicitLanguage: true,
      text, active: true, dirty: true, anchor: position, activePosition: position, ...options,
    };
    h.send(doc);
    return doc;
  }
  async function ask(options) {
    const { path, anchor, activePosition: position } = doc;
    h.send({ type: 'complete', session: ++session, path, version: doc.version, position, anchor, ...options });
    const reply = await h.next('completions');
    assert.equal(reply.session, session);
    if (!reply.none) shown = reply.items;
    return reply.none ? 'none' : reply.items;
  }
  const id = label => shown.find(item => item.label === label).id;
  const send = (label, options) => h.send({
    type: 'acceptCompletion', session, id: id(label), version: doc.version, position: doc.activePosition, anchor: doc.anchor, ...options,
  });
  async function accept(label, options) {
    send(label, options);
    return h.next('completionEdit');
  }
  async function asked() {
    h.command('test.asked');
    return h.message();
  }
  async function details(label) {
    h.send({ type: 'completionDetails', session, id: id(label) });
    const { type, id: from, session: of, ...rest } = await h.next('completionDetails');
    assert.deepEqual([from, of], [id(label), session]);
    return rest;
  }
  return { h, edit, ask, id, accept, asked, details, root: p.root };
}

test('colors are read from names, details and either end of the documentation', async t => {
  const { edit, ask } = await setup(t);
  edit('', undefined, { languageId: 'colors' });
  const items = await ask();
  assert.deepEqual(Object.fromEntries(items.map(({ label, color }) => [label, color?.toString(16).padStart(6, '0')])), {
    '#Ff8000': 'ff8000', detail: 'ff0000', inside: undefined, first: 'ff0000', last: '00ff00', slash: '008080',
    long: '112233', middle: undefined, short: undefined, class: undefined,
  });
});

test('entries carry both descriptions, ranges and commit characters, and those that cannot fit are left out', async t => {
  const { h, edit, ask } = await setup(t);
  edit('stTAIL', pos(2));
  const items = await ask();
  assert.deepEqual(labels(items), ['again', 'both', 'field', 'old', 'partial2', 'steady']);
  assert.deepEqual(items.at(-1), {
    id: 6, label: 'steady', suffix: '(a, b)', note: 'module', detail: 'steady(a, b): void', kind: 0,
    start: 0, asked: 2, replace: 6, commit: '(.->', more: true,
  });
  const find = label => items.find(item => item.label === label);
  assert.equal(find('old').deprecated, true);
  assert.equal(find('both').insert, 'first\nsecond');
  assert.deepEqual([find('again').incomplete, find('old').incomplete], [true, undefined]);
  // Snippets only come for the letters that they have.
  edit('(pa');
  const template = (await ask()).find(item => item.label === 'past');
  assert.deepEqual([template.clipboard, template.snippet, template.note, template.start], [true, true, 'Paste', 1]);
  assert.ok(!labels(await ask()).includes('loop'));
  edit('');
  assert.deepEqual((await ask()).filter(item => item.kind === 28).map(item => [item.label, item.clipboard]), [['loop', undefined], ['past', true]]);
  await h.stop();
});

test('typing on asks incomplete providers alone, and a trigger character those that registered it', async t => {
  const { h, edit, ask, id, asked } = await setup(t);
  edit('s');
  await ask();
  const steady = id('steady'), partial = id('again');
  assert.deepEqual((await asked()).asked.sort(), ['partial 1 Invoke ', 'steady 1 Invoke ']);
  edit('st');
  assert.ok(labels(await ask({ trigger: 'incomplete', retrigger: true })).includes('partial2'));
  assert.deepEqual((await asked()).asked, ['partial 2 TriggerForIncompleteCompletions ']);
  assert.equal(id('steady'), steady);
  assert.notEqual(id('again'), partial);
  // A new word can use everything that is known.
  const known = id('again');
  edit('st s');
  await ask({ retrigger: true, reuse: true });
  assert.deepEqual((await asked()).asked, []);
  assert.deepEqual([id('steady'), id('again')], [steady, known]);
  edit('st s.');
  const items = await ask({ trigger: 'character', character: '.', retrigger: true });
  assert.deepEqual((await asked()).asked, ['steady 5 TriggerCharacter .']);
  assert.notEqual(id('steady'), steady);
  assert.equal(id('again'), known);
  assert.equal(items.find(item => item.label === 'again').asked, 2);
  // Nobody registered this one. The list stays.
  edit('st s.;');
  assert.equal(await ask({ trigger: 'character', character: ';', retrigger: true }), 'none');
  assert.deepEqual((await asked()).asked, []);
  await h.stop();
});

test('a list for a trigger character can be asked for again with the same providers', async t => {
  const { h, edit, ask, asked } = await setup(t);
  edit('a.');
  assert.deepEqual(labels(await ask({ trigger: 'character', character: '.' })), ['both', 'old', 'steady']);
  await asked();
  edit('a');
  h.send({ type: 'dismissCompletion', session: 100 });
  assert.ok(!labels(await ask({ only: 'requested' })).includes('again'));
  assert.deepEqual((await asked()).asked, ['steady 1 Invoke ']);
  await h.stop();
});

test('details resolve once and name their provider', async t => {
  const { h, edit, ask, details, accept, asked } = await setup(t);
  edit('o');
  await ask();
  assert.deepEqual(await details('steady'), {
    detail: 'steady(a, b): void', sort: 'steady', source: 'gpui.suggestion-test(./)', text: 'Plain *text*',
  });
  const old = { detail: 'Resolved detail', sort: 'old', source: 'gpui.suggestion-test(./)', markdown: '**Resolved**' };
  assert.deepEqual(await details('old'), old);
  assert.deepEqual(await details('old'), old);
  assert.equal((await details('loop')).markdown, '```\nfor item {\n\t\n}\n```\n');
  h.result(await accept('old'), undefined, false);
  assert.deepEqual((await asked()).resolved, ['steady', 'old']);
  await h.stop();
});

test('words of open files fill in where no extension answers', async t => {
  const { h, edit, ask, root } = await setup(t, { '[lonely]': { 'editor.wordBasedSuggestions': 'currentDocument' } });
  const other = (name, languageId, text) => h.send({
    type: 'document', path: join(root, name), version: 1, languageId, explicitLanguage: true, text, active: false,
    anchor: pos(0), activePosition: pos(0), dirty: false,
  });
  other('same.txt', 'plaintext', 'shared 0x10 42 -7.5 é_1');
  other('other.lonely', 'lonely', 'foreign');
  edit('only words here her', pos(19));
  const items = await ask();
  assert.deepEqual(labels(items), ['here', 'only', 'shared', 'words', 'é_1']);
  assert.deepEqual(items[0], { id: 1, label: 'here', kind: 18, start: 16, asked: 19 });
  edit('near and far', pos(4), { languageId: 'lonely', path: join(root, 'notes.lonely') });
  assert.deepEqual(labels(await ask()), ['and', 'far']);
  await h.stop();
});

test('settings leave out kinds and put snippets first', async t => {
  const { h, edit, ask } = await setup(t, {
    'editor.snippetSuggestions': 'top', 'editor.suggest.showKeywords': false, 'editor.suggest.showDeprecated': false,
  });
  edit('a');
  assert.deepEqual(labels(await ask()), ['past', 'both', 'field', 'steady']);
  await h.stop();
});

test('the older setting with all kinds counts where no other one is set', async t => {
  const { h, edit, ask } = await setup(t, {
    'editor.suggest.filteredTypes': { keyword: false, field: false, deprecated: false }, 'editor.suggest.showFields': true,
  });
  edit('a');
  const names = labels(await ask());
  assert.deepEqual([...names].sort(), ['both', 'field', 'past', 'steady']);
  await h.stop();
});

test('a snippet prefix in front of the cursor is found for Tab', async t => {
  const { h, edit, ask, accept } = await setup(t, { 'editor.snippetSuggestions': 'none' });
  const doc = edit('  xloop');
  h.send({ type: 'snippetPrefixes', path: doc.path });
  assert.deepEqual(await h.next('snippetPrefixes'), {
    type: 'snippetPrefixes', path: doc.path, languageId: 'plaintext', prefixes: ['loop', 'past'],
  });
  assert.deepEqual((await ask({ only: 'prefix' })).map(item => [item.label, item.start, item.asked]), [['loop', 3, 7]]);
  const change = await accept('loop');
  assert.equal(change.text, '  xfor item {\n  \t\n  }');
  assert.deepEqual(change.tabstops.at(-1), { index: 0, start: 17, end: 17 });
  h.result(change, undefined, false);
  // A selected prefix has to match as a whole.
  edit('  loop', pos(6), { anchor: pos(2) });
  assert.deepEqual((await ask({ only: 'prefix' })).map(item => [item.label, item.start, item.asked]), [['loop', 6, 6]]);
  const selected = await accept('loop');
  assert.equal(selected.text, '  for item {\n  \t\n  }');
  h.result(selected, undefined, false);
  edit('loo');
  assert.deepEqual(await ask({ only: 'prefix' }), []);
  await h.stop();
});

test('every cursor behind the same text gets the suggestion', async t => {
  const { h, edit, ask, accept } = await setup(t);
  edit('  fi\nxfi\nother\n', pos(4), { secondary: [[pos(3, 1), pos(3, 1)], [pos(5, 2), pos(5, 2)]] });
  await ask();
  const both = await accept('both');
  assert.equal(both.text, '  first\n  second\nxfirst\nsecond\notherfirst\nsecond\n');
  assert.deepEqual([both.position, ...both.others], [pos(8, 1), pos(6, 3), pos(6, 5)]);
  h.result(both, undefined, false);
  await ask();
  const field = await accept('field');
  assert.equal(field.text, '  {name}\nx{name}\nother{name}\n');
  assert.deepEqual(field.tabstops.filter(stop => stop.index === 1).map(({ start, end }) => [start, end]), [[3, 7], [11, 15], [23, 27]]);
  assert.deepEqual(field.tabstops.filter(stop => stop.index === 0).map(({ start }) => start), [8, 16, 28]);
  h.result(field, undefined, false);
  edit('a pa\nb', pos(4), { secondary: [[pos(1, 1), pos(1, 1)]] });
  await ask();
  const paste = await accept('past', { clipboard: 'copied' });
  assert.equal(paste.text, 'a [copied|pa|1]\nb[copied|b|2]');
  h.result(paste, undefined, false);
  await h.stop();
});

test('a suggestion replaces what typing added behind the cursor, but nothing further on', async t => {
  const { h, edit, ask, accept } = await setup(t);
  // The bracket that was closed on its own goes with the word.
  edit('x b', pos(1));
  await ask();
  edit('x() b', pos(2), { spans: [{ start: 1, end: 1, length: 2 }] });
  const closed = await accept('field');
  assert.equal(closed.text, '{name} b');
  h.result(closed, undefined, false);
  // A name that changes with the one at the cursor is not part of it.
  edit('<f></f>', pos(2));
  await ask();
  edit('<fi></fi>', pos(3), { spans: [{ start: 2, end: 2, length: 1 }, { start: 6, end: 6, length: 1 }] });
  const linked = await accept('field');
  assert.equal(linked.text, '<{name}></fi>');
  assert.deepEqual(linked.position, pos(7));
  h.result(linked, undefined, false);
  // The same without knowing the edits.
  edit('<f></f>', pos(2));
  await ask();
  edit('<fi></f>', pos(3));
  edit('<fi></fi>', pos(3));
  assert.equal((await accept('field')).text, '<{name}></fi>');
  await h.stop();
});

test('a list can stay to try its other entries, and one command asks again', async t => {
  const { h, edit, ask, accept, id } = await setup(t);
  const doc = edit('f');
  await ask();
  const first = await accept('field', { keep: true });
  h.result(first, undefined, false);
  h.command('test.asked');
  await h.message();
  // The editor took the first one back and tries the next one.
  const next = await accept('again', { keep: true });
  assert.equal(next.text, 'again');
  h.send({ ...doc, version: 2, text: next.text, anchor: next.position, activePosition: next.position });
  h.result(next);
  assert.deepEqual(await h.next('triggerSuggest'), { type: 'triggerSuggest', automatic: true });
  assert.ok(id('field'));
  await h.stop();
});

test('an open list hears about new providers', async t => {
  const { h, edit, ask } = await setup(t);
  edit('l');
  assert.ok(!labels(await ask()).includes('late'));
  h.command('test.late');
  await h.next('completionsChanged');
  assert.ok(labels(await ask({ retrigger: true })).includes('late'));
  h.command('test.late');
  await h.next('completionsChanged');
  h.send({ type: 'dismissCompletion', session: 100 });
  h.command('test.late');
  h.command('test.asked');
  await h.message();
  assert.ok(!h.pendingTypes().includes('completionsChanged'));
  await h.stop();
});

test('the characters that ask for suggestions follow the open file and its providers', async t => {
  const { h, edit, root } = await setup(t);
  const { path } = edit('a');
  let last = await h.next('completionCharacters');
  // The extension can still be starting.
  while (!last.characters) last = await h.next('completionCharacters');
  assert.deepEqual(last, { type: 'completionCharacters', path, characters: './' });
  const other = edit('a', pos(1), { path: join(root, 'other.txt'), languageId: 'patient' });
  assert.deepEqual(await h.next('completionCharacters'), { type: 'completionCharacters', path: other.path, characters: '@' });
  await h.stop();
});

test('text does not wait for a slow import, which follows if its place is still the same', async t => {
  const { h, edit, ask, accept, id } = await setup(t);
  const patient = { languageId: 'patient' };
  const insert = async (typed = '') => {
    edit('top\nend\ns', pos(1, 2), patient);
    await ask();
    const change = await accept('slow');
    assert.equal(change.text, 'top\nend\nslow');
    edit(typed + change.text + '!', pos(5, 2), patient);
    h.result(change);
  };
  await insert();
  const late = await h.next('edit');
  assert.equal(late.text, 'top\nimport slow\nend\nslow!');
  h.result(late);
  await insert('// ');
  await new Promise(done => setTimeout(done, 800));
  assert.ok(!h.pendingTypes().includes('edit'));
  // Nothing happens to a text that changed in between, but somebody waits.
  edit('s', pos(1), patient);
  await ask();
  const slow = id('slow');
  edit('sl', pos(2), patient);
  h.send({ type: 'acceptCompletion', session: 50, id: slow, version: 1, position: pos(1) });
  assert.equal((await h.next('completionDropped')).session, 50);
  await h.stop();
});
