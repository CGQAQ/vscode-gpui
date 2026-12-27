// Both sides of a comparison are documents that languages can be asked about.
import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

const pos = (line, character) => ({ line, character });
const before = 'let one\nuse one\n';
const after = 'let two\nuse two\nbad word\nsee memo:/two.notes\n';

async function open(t, options = {}) {
  const p = project(t);
  if (options.env) p.env = options.env;
  const h = await launch(t, p, resolve('test/texts-fixture'));
  const path = join(p.root, options.name ?? 'plan.notes');
  const { original = fileUri(path).replace('file:', 'code-gpui-index:'), modified = fileUri(path) } = options;
  const compare = (version, [left, right] = [before, after], ...others) => {
    const tab = { id: 'review', kind: 'diff', title: 'Review', original, modified, diffVersion: version, ...options.editor?.(path) };
    h.send({ type: 'diffDocument', tabId: tab.id, original, modified, version, before: left, text: right });
    const tabs = [tab, ...others], active = others.length;
    h.send({ type: 'tabs', active, tabs, groups: [{ id: 1, active, indices: tabs.map((_, i) => i) }] });
  };
  let session = 0;
  const ask = async (type, path, position, extra) => {
    h.send({ type, path, version: 7, session: ++session, position, ...extra });
    const reply = await h.next(type === 'language' ? 'lookup' : type);
    assert.equal(reply.path, path);
    return reply;
  };
  const info = async () => {
    h.command('texts.info');
    return h.message();
  };
  const run = async (name, ...args) => {
    h.send({ type: 'command', id: 'texts.run', args: [name, ...args] });
    return h.message();
  };
  // The extension runs from here on.
  await info();
  return { h, p, path, compare, ask, info, run };
}

test('languages answer about both sides', async t => {
  const { h, path, compare, ask, info } = await open(t);
  compare(7);
  const { version, texts } = await h.next('comparison');
  assert.equal(version, 7);
  assert.deepEqual(texts.map(text => text.languageId), ['notes', 'notes']);
  const [old, now] = texts.map(text => text.path);
  assert.equal(now, 'comparison:7:new:' + path);
  assert.match(old, /^comparison:7:old:git:\/.*plan\.notes\?/);

  // Extensions know the earlier text like that of the Git extension.
  const docs = (await info()).filter(doc => doc.language === 'notes');
  assert.deepEqual(docs.map(doc => doc.text), [before, after]);
  const { path: file, ref } = JSON.parse(new URL(docs[0].uri).search ? decodeURIComponent(new URL(docs[0].uri).search.slice(1)) : '{}');
  assert.deepEqual([file, ref], [path, '~']);

  assert.equal((await ask('language', old, pos(1, 5), { feature: 'hover', id: 1 })).markdown, 'The word **one** in git');
  assert.equal((await ask('language', now, pos(1, 5), { feature: 'hover', id: 2 })).markdown, 'The word **two** in file');
  const { links } = await ask('language', now, pos(1, 5), { feature: 'definition', ask: 3 });
  assert.deepEqual(links.map(link => [link.targetUri, link.targetRange.start]), [[fileUri(path), pos(0, 4)]]);
  const found = await ask('language', old, pos(1, 5), { feature: 'references', ask: 4 });
  assert.deepEqual(found.links.map(link => [link.targetUri, link.targetRange.start.line]), [[docs[0].uri, 0], [docs[0].uri, 1]]);
  assert.equal(found.texts[docs[0].uri], before);
  assert.equal((await ask('semanticTokens', now, undefined, { start: pos(0, 0), end: pos(4, 0) })).data.length, 5);
  assert.equal((await ask('documentLinks', now)).items.length, 1);
  assert.deepEqual((await ask('documentLinks', old)).items, []);
  const mark = (line, from = 4) => ({ kind: 1, start: pos(line, from), end: pos(line, from + 3) });
  for (const [side, marks] of [[old, [mark(0), mark(1)]], [now, [mark(0), mark(1), mark(3, 10)]]]) {
    assert.deepEqual((await ask('documentHighlights', side, pos(1, 5))).items, marks);
  }

  // Nothing can change these texts, and a closed comparison has none.
  h.send({ type: 'language', feature: 'renameSymbol', path: now, version: 7, position: pos(1, 5), anchor: pos(1, 5) });
  h.send({ type: 'tabs', active: -1, tabs: [], groups: [{ id: 1, active: -1, indices: [] }] });
  assert.deepEqual((await info()).filter(doc => doc.language === 'notes'), []);
  assert.equal((await ask('documentLinks', now)).items.length, 0);
  await h.stop();
});

test('the languages of the editor know texts from Git', async t => {
  const env = { CODE_GPUI_BUILTIN_CSS: '1', CODE_GPUI_BUILTIN_HTML: '1' };
  for (const [name, text, position, expected] of [
    ['style.css', '.card { color: red }\n', pos(0, 9), /color of an element's text/i],
    ['page.html', '<main>one</main>\n', pos(0, 2), /main content/i],
  ]) {
    const { h, compare, ask } = await open(t, { env, name });
    compare(7, [text, text + '\n']);
    const [old, now] = (await h.next('comparison')).texts;
    assert.match(old.path, /^comparison:7:old:git:/);
    for (const { path } of [old, now]) {
      assert.match((await ask('language', path, position, { feature: 'hover', id: 1 })).markdown, expected, name);
    }
    await h.stop();
  }
});

test('a side has no language while its file has another text', async t => {
  const { h, path, compare, ask } = await open(t);
  const languages = async () => (await h.next('comparison')).texts.map(text => text?.languageId ?? null);
  compare(7);
  assert.deepEqual(await languages(), ['notes', 'notes']);
  const doc = { type: 'document', path, languageId: 'notes', version: 1, text: after.replaceAll('\n', '\r\n'), dirty: false, active: false };
  h.send(doc);
  h.send({ ...doc, version: 2, text: 'let three\n', dirty: true });
  assert.deepEqual(await languages(), ['notes', null]);
  const key = 'comparison:7:new:' + path;
  assert.equal((await ask('documentLinks', key)).items.length, 0);
  h.send({ ...doc, version: 3 });
  assert.deepEqual(await languages(), ['notes', 'notes']);
  assert.equal((await ask('documentLinks', key)).items.length, 1);
  h.send({ type: 'close', path });
  compare(8, [before, before]);
  assert.deepEqual((await h.next('comparison')).texts.map(text => text.path.split(':')[1]), ['8', '8']);
  await h.stop();
});

test('the modified text in an editor is the active editor of extensions', async t => {
  const { h, path, compare, info, run } = await open(t, { editor: path => ({ path, view: 'text:9', dirty: true }) });
  const doc = { type: 'document', path, languageId: 'notes', version: 1, text: after, dirty: false, active: true };
  h.send(doc);
  compare(7);
  // The editor asks about its text itself.
  assert.deepEqual((await h.next('comparison')).texts.map(text => text?.languageId ?? null), ['notes', null]);
  assert.equal(await run('active'), fileUri(path));
  assert.deepEqual(await run('visible'), [[fileUri(path), 1]]);
  h.send({ ...doc, version: 2, text: 'x' + after, dirty: true });
  assert.equal((await info()).find(doc => doc.uri === fileUri(path)).text, 'x' + after);
  await run('mark');
  const updates = [];
  do updates.push((await h.next('decorations')).update); while (updates.at(-1).kind !== 'set');
  assert.deepEqual([updates.at(-1).path, updates.at(-1).version], [path, 2]);
  assert.deepEqual(await run('tab'), { modified: fileUri(path), dirty: true });
  // Hiding the editor closes the tab around it.
  h.send({ type: 'command', id: 'texts.run', args: ['hide'] });
  const closing = await h.next('closeTabs');
  assert.deepEqual(closing.ids, ['review']);
  h.result(closing);
  assert.equal(await h.message(), null);
  await h.stop();
});

test('the original of two files can be the active editor', async t => {
  const other = join(project(t).root, 'old.notes');
  const { h, path, compare, run } = await open(t, {
    original: fileUri(other), editor: () => ({ path: other, view: 'text:9', typesOriginal: true }),
  });
  const doc = { type: 'document', path: other, languageId: 'notes', version: 1, text: before, dirty: false, active: true };
  h.send(doc);
  compare(7);
  const { texts } = await h.next('comparison');
  assert.deepEqual(texts.map(text => text?.path ?? null), [null, 'comparison:7:new:' + path]);
  assert.equal(await run('active'), fileUri(other));
  assert.deepEqual(await run('visible'), [[fileUri(other), 1]]);
  await h.stop();
});

test('the file that somebody edits in a list is the active editor of extensions', async t => {
  const { h, path, run } = await open(t);
  h.send({ type: 'document', path, languageId: 'notes', version: 1, text: after, dirty: false, active: true });
  const show = editor => {
    const list = { id: 'list', kind: 'changes', title: 'Changes', listVersion: 1, source: null, ...editor };
    h.send({ type: 'multiDiffList', version: 1, files: [[null, fileUri(path)]] });
    h.send({ type: 'tabs', active: 0, tabs: [list], groups: [{ id: 1, active: 0, indices: [0] }] });
  };
  show({ path, view: 'text:9', dirty: true });
  assert.equal(await run('active'), fileUri(path));
  assert.deepEqual(await run('visible'), [[fileUri(path), 1]]);
  show();
  assert.equal(await run('active'), null);
  await h.stop();
});

test('languages know the files of a list while they are on the screen', async t => {
  const { h, path, ask, info } = await open(t);
  writeFileSync(path, after);
  h.send({ type: 'multiDiffList', version: 1, files: [[fileUri(path), fileUri(path)]] });
  const list = { id: 'list', kind: 'changes', title: 'Changes', listVersion: 1, source: null };
  h.send({ type: 'tabs', active: 0, tabs: [list], groups: [{ id: 1, active: 0, indices: [0] }] });
  const show = (sides, version = 7) => h.send({
    type: 'moreEditors', texts: sides.map(([side, text]) => ({ id: 'more:list ' + side, version, text })),
    editors: sides.map(([side]) => ({ id: 'more:list ' + side, side, version, selections: [[pos(0, 0), pos(0, 0)]], ranges: [],
      uri: side === 'old' ? fileUri(path).replace('file:', 'code-gpui-index:') : fileUri(path) })),
  });
  show([['old', before], ['new', after]]);
  // The file is read from the disk first.
  let told;
  do told = await h.next('comparison'); while (!told.texts[1]);
  assert.equal(told.version, 7);
  const [old, now] = told.texts.map(text => text.path);
  assert.deepEqual([old.slice(0, 21), now], ['comparison:7:old:git:', 'comparison:7:new:' + path]);
  const hints = async key => (await ask('inlayHints', key, undefined, { start: pos(0, 0), end: pos(1, 7) })).items.map(({ label, position }) => [label, position.line]);
  const lenses = async key => (await ask('codeLenses', key, undefined, { compared: true })).items.map(({ title, line }) => [title, line]);
  for (const [key, title] of [[old, '2 in git'], [now, '3 in file']]) {
    assert.deepEqual([await hints(key), await lenses(key)], [[[': note', 0]], [[title, 0]]]);
  }

  // A text that is not that of the file has no language.
  show([['old', before], ['new', 'let three\n']], 8);
  told = await h.next('comparison');
  assert.deepEqual([told.version, told.texts.map(text => text?.languageId ?? null)], [8, ['notes', null]]);
  show([]);
  assert.deepEqual([await hints(old), await lenses(now)], [[], []]);
  assert.deepEqual((await info()).filter(doc => doc.uri.startsWith('git:')), []);
  await h.stop();
});

test('an extension can open the text of a side', async t => {
  const { h, compare, info } = await open(t, { modified: 'memo:/one.notes' });
  compare(7);
  await h.next('comparison');
  assert.equal((await info()).find(doc => doc.uri === 'memo:/one.notes').text, after);
  h.command('texts.open');
  const shown = await h.next('virtualDocument');
  compare(7, undefined, { id: 'memo', kind: 'virtual', uri: shown.uri, title: shown.title, dirty: false });
  h.result(shown);
  assert.match(shown.text, /^let one\nuse two/);
  assert.equal((await h.next('comparison')).texts[1], null);
  assert.equal((await info()).filter(doc => doc.uri === 'memo:/one.notes').length, 1);
  await h.stop();
});
