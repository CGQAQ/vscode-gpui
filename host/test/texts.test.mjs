// New files without a name and files of extensions' file systems get the
// same answers from languages as files do.
import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project, suggestions } from './helpers.mjs';

const pos = (line, character) => ({ line, character });
const untitled = 'untitled:Untitled-1';
const text = 'let one\nuse one\nbad  word\n';

async function start(t, env, ...extensions) {
  const p = project(t);
  p.env = env;
  const h = await launch(t, p, ...extensions);
  let session = 0;
  const doc = {
    type: 'document', path: untitled, languageId: 'plaintext', explicitLanguage: true, version: 1,
    text, dirty: true, crlf: false, active: true, anchor: pos(0, 5), activePosition: pos(0, 5),
  };
  const send = (type, extra) => h.send({ type, path: doc.path, version: doc.version, session: ++session, position: doc.activePosition, ...extra });
  const edit = (languageId, text, at = pos(0, 5)) => {
    Object.assign(doc, { languageId, text, version: doc.version + 1, anchor: at, activePosition: at });
    h.send(doc);
  };
  const ask = async (type, extra) => {
    send(type, extra);
    const reply = await h.next({ language: 'lookup', signature: 'signatures', complete: 'completions' }[type] ?? type);
    assert.equal(reply.path, doc.path);
    assert.equal(reply.version, doc.version);
    return reply;
  };
  const run = async (name, ...args) => {
    h.send({ type: 'command', id: 'texts.run', args: [name, ...args] });
    return h.message();
  };
  const info = async uri => {
    h.command('texts.info');
    return (await h.message()).find(doc => doc.uri === uri);
  };
  return { h, p, doc, send, edit, ask, run, info, ...suggestions(h) };
}

const notes = t => start(t, undefined, resolve('test/texts-fixture'));

// Open `memo:/one.notes` the way the editor does. Requests then name it by
// its URI.
async function memo({ h, doc }) {
  h.command('texts.open');
  const open = await h.next('virtualDocument');
  const { uri, model, version, languageId } = open;
  h.send({ type: 'tabs', active: 0, tabs: [{ id: 'memo', kind: 'virtual', uri, title: open.title, dirty: false }],
    groups: [{ id: 1, active: 0, indices: [0] }] });
  h.result(open);
  Object.assign(doc, { path: uri, version, text: open.text, languageId, model });
  const select = position => {
    doc.anchor = doc.activePosition = position;
    h.send({ type: 'virtualSelection', uri, model, version: doc.version, anchor: position, activePosition: position });
  };
  const change = text => {
    Object.assign(doc, { text, version: doc.version + 1 });
    h.send({ type: 'virtualChanged', uri, model, version: doc.version, text, crlf: false, dirty: true });
  };
  select(pos(0, 5));
  return { select, change, uri, model };
}

test('a new file is a document of its own, which extensions can edit, show and save', async t => {
  const { h, doc, edit, run, info } = await notes(t);
  h.send({ type: 'tabs', active: 0, tabs: [{ id: 'new', kind: 'text', path: untitled, title: 'Untitled-1', dirty: true }],
    groups: [{ id: 1, active: 0, indices: [0] }] });
  h.send({ ...doc, tabId: 'new' });
  assert.deepEqual(await info(untitled), { uri: untitled, language: 'plaintext', text, dirty: true, untitled: true });
  edit('notes', text);
  assert.equal((await info(untitled)).language, 'notes');
  assert.equal(await run('active'), untitled);
  await painted({ h, doc, run });

  h.send({ type: 'command', id: 'texts.run', args: ['insert', 'new '] });
  const change = await h.next('edit');
  assert.deepEqual([change.path, change.version, change.text], [untitled, doc.version, 'new ' + text]);
  h.result(change, null, false);
  assert.equal(await h.message(), false);
  h.send({ type: 'command', id: 'texts.run', args: ['replace', untitled, 'x'] });
  const batch = await h.next('edit');
  assert.deepEqual([batch.path, batch.text], [untitled, 'x' + text]);
  h.result(batch);
  assert.equal(await h.message(), true);

  h.send({ type: 'command', id: 'texts.run', args: ['save'] });
  const save = await h.next('saveAsRequest');
  assert.deepEqual(save.target, { kind: 'text', path: untitled, version: doc.version });
  h.result(save, null, false);
  assert.equal(await h.message(), false);
  assert.equal(await run('language', 'plaintext'), 'plaintext');
  assert.deepEqual((({ type, path, languageId }) => ({ type, path, languageId }))(await h.next('mode')),
    { type: 'mode', path: untitled, languageId: 'plaintext' });
  // It can be shown, but an extension can't have the same name again.
  assert.equal(await run('show', untitled), untitled);
  h.send({ type: 'close', path: untitled });
  assert.equal(await info(untitled), undefined);
  await h.stop();
});

const painted = async ({ h, doc, run }) => {
  await run('mark');
  const updates = [];
  do updates.push((await h.next('decorations')).update); while (updates.at(-1).kind !== 'set');
  const { path, version, ranges } = updates.at(-1);
  assert.deepEqual([path, version, ranges], [doc.path, doc.version, [[0, 0, 0, 3]]]);
};

const features = async ({ h, doc, ask, send }, scheme) => {
  const hover = await ask('language', { feature: 'hover', id: 1 });
  assert.equal(hover.markdown, 'The word **one** in ' + scheme);
  const { items } = await ask('complete', { anchor: doc.anchor });
  assert.equal(items.find(item => item.label === 'alphabet').detail, scheme);
  assert.equal((await ask('signature')).signatures[0].label, 'algebra(x) in ' + scheme);
  const { links } = await ask('language', { feature: 'definition', id: 2 });
  assert.deepEqual(links.map(link => link.targetUri), [doc.path]);
  const all = { start: pos(0, 0), end: pos(3, 0) };
  assert.equal((await ask('inlayHints', all)).items.length, 1);
  assert.equal((await ask('semanticTokens', all)).data.length, 5);
  assert.equal((await ask('codeLenses')).items.length, 1);
  assert.equal((await ask('documentSymbols')).items[0].name, 'one');
  send('codeActions', { purpose: 'lightbulb', start: pos(2, 0), end: pos(2, 0) });
  const actions = await h.next('codeActions');
  assert.deepEqual([actions.path, actions.count], [doc.path, 1]);
};

test('every language feature answers for a new file', async t => {
  const editor = await notes(t);
  const { h, edit, ask } = editor;
  h.send(editor.doc);
  edit('notes', text, pos(0, 5));
  const { items } = await h.next('diagnostics');
  assert.deepEqual(items.map(({ path, message }) => [path, message]), [[untitled, 'This word is bad']]);
  await features(editor, 'untitled');
  const { links } = await ask('language', { feature: 'references', ask: 3 });
  assert.equal(links.length, 2);
  h.command('editor.action.formatDocument');
  const formatted = await h.next('edit');
  assert.deepEqual([formatted.path, formatted.text], [untitled, text.replace('  ', ' ')]);
  h.result(formatted);
  await h.stop();
});

test('every language feature answers for a file of another file system', async t => {
  const editor = await notes(t);
  const { h, doc, ask } = editor;
  const { change, select, uri, model } = await memo(editor);
  assert.equal(uri, 'memo:/one.notes');
  const { items } = await h.next('diagnostics');
  assert.deepEqual(items.map(({ path }) => path), [uri]);
  await features(editor, 'memo');
  await painted(editor);

  // References reach the other file, whose text comes along.
  const found = await ask('language', { feature: 'references', ask: 3 });
  assert.deepEqual(found.links.map(link => link.targetUri), [uri, 'memo:/two.notes']);
  assert.equal(found.texts['memo:/two.notes'], 'let two\nuse one\n');
  h.send({ type: 'openText', uri: 'memo:/two.notes', line: 1, character: 4, preview: true });
  const other = await h.next('virtualDocument');
  assert.deepEqual([other.uri, other.preview, other.anchor], ['memo:/two.notes', true, pos(1, 4)]);
  h.result(other);

  h.command('editor.action.formatDocument');
  const formatted = await h.next('edit');
  assert.deepEqual([formatted.path, formatted.version, formatted.format], [uri, 1, 'reveal']);
  assert.ok(formatted.text.includes('bad word'));
  h.result(formatted);
  h.send({ type: 'command', id: 'texts.run', args: ['snippet', '${1:a}!'] });
  const snippet = await h.next('edit');
  assert.deepEqual([snippet.path, snippet.tabstops[0]], [uri, { index: 1, start: 0, end: 1 }]);
  h.result(snippet);
  assert.equal(await h.message(), true);

  // Nobody waits for the answer to a question about an old version.
  const { version } = doc;
  change('let other\n');
  editor.send('language', { feature: 'definition', id: 8, version });
  assert.equal((await h.next('lookup')).links, undefined);
  select(pos(0, 5));
  h.send({ type: 'virtualLanguage', uri, languageId: 'plaintext' });
  const plain = await h.next('virtualDocument');
  assert.deepEqual([plain.languageId, plain.model, plain.requestId], ['plaintext', model, undefined]);
  doc.languageId = 'plaintext';
  assert.equal((await ask('language', { feature: 'hover', id: 9 })).markdown, '');
  await h.stop();
});

test('built-in languages take part in new files', async t => {
  const env = { CODE_GPUI_BUILTIN_CSS: '1', CODE_GPUI_BUILTIN_JSON: '1', CODE_GPUI_BUILTIN_HTML: '1',
    CODE_GPUI_BUILTIN_TYPESCRIPT: '1', CODE_GPUI_BUILTIN_MARKDOWN: '1' };
  const { h, doc, edit, ask, suggest } = await start(t, env);
  h.send(doc);
  // Some languages only check texts that have a tab.
  h.send({ type: 'tabs', active: 0, tabs: [{ id: 'new', kind: 'text', path: untitled, title: 'Untitled-1', dirty: true }],
    groups: [{ id: 1, active: 0, indices: [0] }] });
  // Those of the text before may still come in.
  async function problem(message) {
    for (;;) {
      const { items } = await h.next('diagnostics');
      if (items.length === 1 && items[0].path === untitled && items[0].message === message) return;
    }
  }
  edit('css', '.card { dis }\n', pos(0, 11));
  assert.ok((await suggest(doc)).some(item => item.label === 'display'));
  edit('json', '{ "a": 1, }', pos(0, 0));
  await problem('Trailing comma');
  edit('json', '{"a":1}', pos(0, 0));
  h.send({ type: 'formatPasted', path: untitled, version: doc.version, range: { start: pos(0, 0), end: pos(0, 7) } });
  const pasted = await h.next('edit');
  assert.deepEqual([pasted.path, pasted.text.replaceAll(/\s/g, '')], [untitled, '{"a":1}']);
  assert.match(pasted.text, /\n/);
  h.result(pasted, null, false);
  edit('html', '<p id="top"></p><a href="#top"></a>', pos(0, 1));
  assert.deepEqual((await ask('documentSymbols')).items.map(item => item.name), ['p#top', 'a']);
  h.send({ type: 'language', feature: 'htmlAutoInsert', path: untitled, version: doc.version, position: pos(0, 12), character: '>' });
  edit('typescript', 'const answer: string = 42;\nanswer;\n', pos(1, 2));
  await problem("Type 'number' is not assignable to type 'string'.");
  assert.match((await ask('language', { feature: 'hover', id: 1 })).markdown, /const answer: string/);
  const { links } = await ask('language', { feature: 'definition', id: 2 });
  assert.deepEqual(links.map(link => [link.targetUri, (link.targetSelectionRange ?? link.targetRange).start]), [[untitled, pos(0, 6)]]);
  h.send({ type: 'language', feature: 'renameSymbol', path: untitled, version: doc.version, position: pos(1, 2), anchor: pos(1, 2) });
  h.result(await h.next('pick'), 'result');
  const renamed = await h.next('edit');
  assert.deepEqual([renamed.path, renamed.text], [untitled, 'const result: string = 42;\nresult;\n']);
  h.result(renamed);
  edit('markdown', '# Title\n\n## Part\n', pos(0, 1));
  assert.equal((await ask('documentSymbols')).items[0].name, '# Title');
  await h.stop();
});
