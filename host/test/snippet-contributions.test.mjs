import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

const pos = (character, line = 0) => ({ line, character });
const action = 'editor.action.insertSnippet';
const expected = 'console.log("value", value);';

async function setup(t, text = '', position = pos(text.length), anchor = position, languageId = 'javascript') {
  const p = project(t);
  const root = join(p.dir, 'extra');
  mkdirSync(root);
  writeFileSync(join(root, 'package.json'), JSON.stringify({
    name: 'extra', version: '1.0.0', publisher: 'test', engines: { vscode: '^1.90.0' },
    contributes: { snippets: [{ path: './extra.json', language: 'javascript' }] },
  }));
  writeFileSync(join(root, 'extra.json'), JSON.stringify({
    Wrap: { body: ['if (${1:condition}) {', '    $TM_SELECTED_TEXT', '}$0'] },
    Loop: { prefix: ['for-of', 'loop'], body: 'for (const ${1:item} of ${2:list}) {$0}' },
  }));
  const h = await launch(t, p, resolve('../examples/javascript-snippets'), root);
  const doc = { type: 'document', path: p.path, version: 1, languageId, explicitLanguage: true, text,
    activePosition: position, anchor, dirty: false, active: true };
  h.send(doc);
  const insert = options => h.send({ type: 'command', id: action, args: [options] });
  const suggest = async options => {
    h.send({ type: 'complete', path: p.path, session: 1, version: 1, position, anchor, ...options });
    return (await h.next('completions')).items;
  };
  const accept = ({ id }) => h.send({ type: 'acceptCompletion', session: 1, id, version: 1, position, anchor });
  return { h, doc, insert, suggest, accept };
}

test('a code-free snippet pack participates in automatic completion and replaces the typed word only', async t => {
  const { h, suggest, accept } = await setup(t, '🐈 logp');
  const items = await suggest();
  assert.deepEqual(items.map(i => [i.label, i.note]), [['logpair', 'Log a named value'], ['🐈', undefined]]);
  assert.equal(items[0].kind, 28);
  assert.match(items[0].detail, /JavaScript Snippets/);
  accept(items[0]);
  const edit = await h.next('completionEdit');
  assert.equal(edit.text, '🐈 ' + expected);
  assert.deepEqual(edit.tabstops, [
    { index: 1, start: 16, end: 21 }, { index: 1, start: 24, end: 29 }, { index: 0, start: 31, end: 31 },
  ]);
  h.result(edit);
  await h.stop();
});

test('manual suggestions skip prefixless entries and replace the entire hyphenated prefix', async t => {
  const { h, suggest, accept } = await setup(t, '  for-o');
  const own = ['for', 'for-of', 'loglevel', 'logpair', 'loop'];
  const items = (await suggest()).filter(i => own.includes(i.label));
  // The editor filters. Only the one that was typed starts before the hyphen.
  // JavaScript has a "for" of its own.
  assert.deepEqual(items.map(i => [i.label, i.start]),
    [['for', 6], ['for', 6], ['for-of', 2], ['loglevel', 6], ['logpair', 6], ['loop', 6]]);
  accept(items[2]);
  const edit = await h.next('completionEdit');
  assert.equal(edit.text, '  for (const item of list) {}');
  h.result(edit);
  await h.stop();
});

test('Insert Snippet lists prefixless entries and replaces a reversed selection', async t => {
  const { h } = await setup(t, '🧪 before!', pos(3), pos(9));
  h.command(action);
  const pick = await h.next('pick');
  assert.equal(pick.title, 'Insert Snippet');
  assert.ok(pick.items.some(i => i.label === 'Wrap'));
  const chosen = pick.items.find(i => i.label === 'logpair');
  assert.deepEqual([chosen.description, chosen.detail, chosen.group],
    ['Log a named value', 'Log a variable alongside its name.', 'JavaScript Snippets']);
  h.result(pick, chosen.handle);
  const edit = await h.next('edit');
  assert.equal(edit.text, '🧪 ' + expected + '!');
  assert.equal(edit.tabstops[0].start, 16);
  h.result(edit);
  await h.stop();
});

test('a snippet hidden in the list is not suggested any more, and the one used last comes first', async t => {
  const { h, doc, suggest, accept } = await setup(t, 'l');
  const own = ['logpair', 'loglevel', 'loop', 'for-of'];
  const suggested = async () => (await suggest()).map(item => item.label).filter(label => own.includes(label)).sort();
  const listed = pick => pick.items.filter(item => own.includes(item.label)).map(item => item.label);
  assert.deepEqual(await suggested(), ['loglevel', 'logpair', 'loop']);
  h.command(action);
  let pick = await h.next('pick');
  assert.deepEqual(listed(pick), ['logpair', 'loglevel', 'for-of', 'loop']);
  const press = async label => {
    const { handle } = pick.items.find(item => item.label === label);
    h.send({ type: 'quickInput', ...pick.options.live, action: 'button', item: handle, handle: 0 });
    return pick = await h.next('pick');
  };
  const row = label => {
    const { description, buttons: [{ tooltip }] } = pick.items.find(item => item.label === label);
    return [description, tooltip];
  };
  assert.deepEqual(row('loop'), ['Loop', 'Hide from IntelliSense']);
  // It has two names, and both are hidden.
  await press('loop');
  const hidden = ['Loop (hidden from IntelliSense)', 'Show in IntelliSense'];
  assert.deepEqual([row('loop'), row('for-of')], [hidden, hidden]);
  assert.ok(pick.options.keepScroll);
  assert.ok(!(await h.next('snippetPrefixes')).prefixes.includes('loop'));
  await press('logpair');
  await press('logpair');
  assert.deepEqual(row('logpair'), ['Log a named value', 'Hide from IntelliSense']);
  // It can still be chosen in the list.
  h.result(pick, pick.items.find(item => item.label === 'loop').handle);
  h.result(await h.next('edit'));
  assert.deepEqual(await suggested(), ['loglevel', 'logpair']);
  const items = await suggest();
  accept(items.find(item => item.label === 'loglevel'));
  h.result(await h.next('completionEdit'));
  h.send({ ...doc, version: 2 });
  h.command(action);
  pick = await h.next('pick');
  assert.deepEqual(listed(pick), ['loglevel', 'for-of', 'loop', 'logpair']);
  await press('for-of');
  assert.deepEqual(row('loop'), ['Loop', 'Hide from IntelliSense']);
  h.result(pick, 0, false);
  h.send({ ...doc, version: 3 });
  h.send({ type: 'complete', path: doc.path, session: 2, version: 3, position: pos(1), anchor: pos(1) });
  assert.ok((await h.next('completions')).items.some(item => item.label === 'loop'));
  await h.stop();
});

test('picker cancellation and selection changes discard the pending edit', async t => {
  const { h, doc, insert } = await setup(t, 'abc');
  h.command(action);
  h.result(await h.next('pick'), 0, false);
  h.command(action);
  const pick = await h.next('pick');
  h.send({ type: 'selection', path: doc.path, anchor: pos(0), activePosition: pos(0) });
  h.result(pick, 0);
  insert({ snippet: 'fresh' });
  const edit = await h.next('edit');
  assert.equal(edit.text, 'freshabc');
  h.result(edit);
  await h.stop();
});

test('the catalog respects the document language and a named snippet can override it', async t => {
  const { h, insert, suggest } = await setup(t, '', pos(0), pos(0), 'rust');
  assert.deepEqual(await suggest(), []);
  h.command(action);
  assert.match((await h.next('message')).text, /No snippets available for rust/);
  insert({ langId: 'javascript', name: 'Log a named value' });
  const edit = await h.next('edit');
  assert.equal(edit.text, expected);
  h.result(edit);
  await h.stop();
});

test('selecting a named wrapper preserves literal snippet syntax, line endings and indentation', async t => {
  const source = '  const x = "$1";\r\n  print(x);';
  const { h, insert } = await setup(t, source, pos(11, 1), pos(2));
  insert({ name: 'Wrap' });
  const edit = await h.next('edit');
  const result = '  if (condition) {\n      const x = "$1";\n      print(x);\n  }';
  assert.equal(edit.text, result.replaceAll('\n', '\r\n'));
  assert.deepEqual(edit.tabstops, [
    { index: 1, start: 6, end: 15 }, { index: 0, start: result.length, end: result.length },
  ]);
  h.result(edit);
  await h.stop();
});

test('command templates resolve file and line variables before computing UTF-16 field positions', async t => {
  const { h, insert } = await setup(t, 'one\n🧪', pos(2, 1), pos(0, 1));
  insert({ snippet: '$TM_FILENAME_BASE:$TM_LINE_NUMBER:${1:$SELECTION}=$1' });
  const edit = await h.next('edit');
  assert.equal(edit.text, 'one\ntest:2:🧪=🧪');
  assert.deepEqual(edit.tabstops, [
    { index: 1, start: 11, end: 13 }, { index: 1, start: 14, end: 16 }, { index: 0, start: 16, end: 16 },
  ]);
  h.result(edit);
  await h.stop();
});

test('malformed selection transforms and excessive linked expansion fail before any replacement', async t => {
  const { h, insert } = await setup(t, 'selected', pos(8), pos(0));
  insert({ snippet: '${TM_SELECTED_TEXT/(/$1/}' });
  assert.match((await h.next('error')).text, /Invalid snippet variable transform/);
  insert({ snippet: '${1:' + 'x'.repeat(65500) + '}' + '$1'.repeat(300) });
  assert.match((await h.next('error')).text, /exceeds 16 MiB/);
  insert({ snippet: '($TM_SELECTED_TEXT)' });
  const edit = await h.next('edit');
  assert.equal(edit.text, '(selected)');
  h.result(edit);
  await h.stop(/Error: (Invalid snippet variable transform|Expanded snippet exceeds 16 MiB)/g);
});

test('selection transforms see extra indentation and preserve literal dollars, CRLF and linked offsets', async t => {
  const { h, insert } = await setup(t, '  one $1\r\n  🐈 two', pos(8, 1), pos(2));
  insert({ snippet: '{\n  ${1:${TM_SELECTED_TEXT/([a-z]+)/${1:/upcase}/g}}\n}$0' });
  const edit = await h.next('edit');
  const text = '  {\n    ONE $1\n    🐈 TWO\n  }';
  assert.equal(edit.text, text.replaceAll('\n', '\r\n'));
  assert.deepEqual(edit.tabstops, [
    { index: 1, start: 8, end: text.lastIndexOf('\n') }, { index: 0, start: text.length, end: text.length },
  ]);
  h.result(edit);
  await h.stop();
});

test('a reversed selection uses the active word, line and transformed selection', async t => {
  const { h, insert } = await setup(t, 'first\nlast', pos(0), pos(4, 1));
  insert({ snippet: '$TM_CURRENT_WORD:$TM_LINE_NUMBER:${SELECTION/(first)\\n(last)/$2-$1/}' });
  const edit = await h.next('edit');
  assert.equal(edit.text, 'first:1:last-first');
  h.result(edit);
  await h.stop();
});

test('a pathological transform times out without replacing text or blocking subsequent commands', async t => {
  const text = 'a'.repeat(4096) + '!';
  const { h, insert } = await setup(t, text, pos(text.length), pos(0));
  insert({ snippet: '${SELECTION/^(a+)+$/x/}' });
  assert.match((await h.next('error')).text, /Snippet variable transform timed out/);
  insert({ snippet: '${SELECTION/!$/?/}' });
  const edit = await h.next('edit');
  assert.equal(edit.text, text.slice(0, -1) + '?');
  h.result(edit);
  await h.stop(/Error: Snippet variable transform timed out/g);
});
