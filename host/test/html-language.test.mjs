import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

const pos = (line, character) => ({ line, character });

async function editor(t, settings = {}) {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_HTML: '1' };
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  const h = await launch(t, p);
  assert.deepEqual(h.ready.extensions, []);
  let version = 0, session = 0;
  function edit(name, text, position = pos(0, 0), anchor = position) {
    const doc = {
      type: 'document', path: join(p.root, name), version: ++version, languageId: 'plaintext',
      text, dirty: true, active: true, anchor, activePosition: position,
    };
    h.send(doc);
    return doc;
  }
  function send(type, doc, extra = {}) {
    h.send({ type, path: doc.path, version: doc.version, position: doc.activePosition, session: ++session, ...extra });
  }
  async function ask(type, doc, extra) {
    send(type, doc, extra);
    if (type === 'language') return h.next('lookup');
    return (await h.next(type === 'complete' ? 'completions' : type)).items;
  }
  async function accept(index) {
    h.send({ type: 'acceptCompletion', session, index });
    return h.next('completionEdit');
  }
  function typed(text, caret = text.length) {
    const doc = edit('page.html', text, pos(0, caret));
    send('language', doc, { feature: 'htmlAutoInsert', character: text[caret - 1] });
    return doc;
  }
  return { h, edit, send, ask, accept, typed, root: p.root };
}

test('HTML tag and attribute completion replace partial identifiers and leave a snippet field', async t => {
  const { h, edit, ask, accept } = await editor(t, { 'html.completion.attributeDefaultValue': 'singlequotes' });
  const text = '🌏 <arti';
  const doc = edit('page.htm', text, pos(0, text.length));
  assert.equal((await h.next('mode')).languageId, 'html');
  const items = await ask('complete', doc);
  assert.equal(items[0].label, 'article');
  const tag = await accept(0);
  assert.equal(tag.text, '🌏 <article');
  assert.deepEqual(tag.position, pos(0, tag.text.length));
  h.result(tag, null, false);
  const image = edit('page.htm', '<img al>', pos(0, 7));
  const attrs = await ask('complete', image, { automatic: true, triggerCharacter: 'l' });
  const alt = await accept(attrs.findIndex(item => item.label === 'alt'));
  assert.equal(alt.text, "<img alt=''>");
  assert.deepEqual(alt.tabstops[0], { index: 1, start: 10, end: 10 });
  h.result(alt);
  await h.stop();
});

test('typing >, </ and = closes tags and quotes with version and caret guards', async t => {
  const { h, typed } = await editor(t);
  for (const [input, output, offset] of [
    ['🌏 <article>', '🌏 <article></article>', 0],
    ['<div><section></', '<div><section></section>', 8],
    ['<img alt=', '<img alt=""', 1],
  ]) {
    const doc = typed(input);
    const change = await h.next('edit');
    assert.equal(change.version, doc.version);
    assert.equal(change.text, output);
    const target = pos(0, input.length + offset);
    assert.deepEqual(change.selection, { before: [doc.activePosition, doc.activePosition], after: [target, target] });
    h.result(change);
  }
  await h.stop();
});

test('HTML ignores stale versions, moved selections, void tags, duplicates and nonmarkup triggers', async t => {
  const { h, edit, send, ask, typed } = await editor(t);
  const trigger = { feature: 'htmlAutoInsert', character: '>' };
  const first = typed('<main>');
  h.send({ type: 'selection', path: first.path, version: first.version, anchor: pos(0, 2), activePosition: pos(0, 2) });
  await ask('documentSymbols', first);
  const moved = edit('page.html', '<aside>', pos(0, 3));
  send('language', first, trigger);
  send('language', moved, { ...trigger, position: pos(0, 7) });
  for (const [input, caret] of [['<img>'], ['<div></div>', 5], ['<a id="x">', 6], ['a >'], ['<!-- <div>']]) {
    await ask('documentSymbols', typed(input, caret));
  }
  const last = typed('<main>');
  const change = await h.next('edit');
  assert.equal(change.version, last.version);
  assert.equal(change.text, '<main></main>');
  h.result(change);
  await h.stop();
});

test('HTML respects disabled tag closing and configured quote style', async t => {
  const { h, typed, ask } = await editor(t, {
    'html.autoClosingTags': false, 'html.completion.attributeDefaultValue': 'singlequotes',
  });
  await ask('documentSymbols', typed('<section>'));
  const doc = typed('<section title=');
  const change = await h.next('edit');
  assert.equal(change.version, doc.version);
  assert.equal(change.text, "<section title=''");
  h.result(change);
  await h.stop();
});

test('HTML supports paired editing, matching-tag navigation, hover, folding, symbols and rename on unsaved text', async t => {
  const { h, root, ask, send, edit } = await editor(t);
  const source = '<article>\r\n  <div id="a">🌏</div>\r\n</article>';
  writeFileSync(join(root, 'page.html'), '<br>');
  const doc = edit('page.html', source, pos(1, 4));
  const symbols = await ask('documentSymbols', doc);
  assert.deepEqual(symbols.map(s => s.name), ['article', 'div#a']);
  assert.equal(symbols[1].container, 'article');
  assert.deepEqual(await ask('foldingRanges', doc), [{ start: 0, end: 2 }]);
  assert.deepEqual((await ask('selectionRanges', doc))[0], { start: pos(1, 3), end: pos(1, 6) });
  const definition = (await ask('language', doc, { feature: 'definition' })).links[0];
  assert.equal(definition.targetUri, fileUri(doc.path));
  assert.deepEqual(definition.targetRange, { start: pos(1, 18), end: pos(1, 21) });
  const refs = (await ask('language', doc, { feature: 'references' })).links;
  assert.deepEqual(refs.map(r => r.targetRange.start), [pos(1, 3), pos(1, 18)]);
  assert.deepEqual((await ask('documentHighlights', doc)).map(r => r.start), [pos(1, 3), pos(1, 18)]);
  const hover = await ask('language', doc, { feature: 'hover' });
  assert.match(hover.markdown, /div element/);
  assert.match(hover.markdown, /MDN Reference/);
  assert.doesNotMatch(hover.markdown, /data:image/);
  h.command('editor.action.linkedEditing');
  const linked = await h.next('edit');
  assert.equal(linked.text, source);
  assert.deepEqual(linked.tabstops, [
    { index: 1, start: 13, end: 16 }, { index: 1, start: 28, end: 31 }, { index: 0, start: 16, end: 16 },
  ]);
  h.result(linked);
  send('language', doc, { feature: 'renameSymbol' });
  const prompt = await h.next('pick');
  assert.equal(prompt.initialValue, 'div');
  h.result(prompt, 'section');
  const change = await h.next('edit');
  assert.equal(change.version, doc.version);
  assert.equal(change.text, source.replaceAll('div', 'section'));
  h.result(change);
  assert.equal(readFileSync(doc.path, 'utf8'), '<br>');
  await h.stop();
});

test('HTML links resolve same-document anchors and relative references without loading resources', async t => {
  const { h, edit, ask, root } = await editor(t);
  const text = '<a href="#here">Jump</a>\n<div id="here"><img src="./pic.png"></div>\n<a href="javascript:bad()">Skip</a>';
  const doc = edit('links.html', text);
  await h.next('refreshDocumentLinks');
  const links = await ask('documentLinks', doc);
  assert.deepEqual(links.map(link => link.start), [pos(0, 9), pos(1, 25)]);
  const anchor = (await ask('language', doc, { feature: 'definition', position: pos(0, 11) })).links[0];
  assert.equal(anchor.targetUri, fileUri(doc.path));
  assert.deepEqual(anchor.targetRange.start, pos(1, 8));
  assert.match((await ask('language', doc, { feature: 'hover', position: pos(0, 11) })).markdown, /2,9/);
  assert.match((await ask('language', doc, { feature: 'hover', position: pos(1, 28) })).markdown, /pic\.png/);
  assert.equal(existsSync(join(root, 'pic.png')), false);
  await h.stop();
});

test('HTML document and range formatting honor indentation, preserve CRLFs and leave script content untouched', async t => {
  const { h, send, edit } = await editor(t, { '[html]': { 'editor.tabSize': 2 } });
  const first = '<div><section>Hi</section></div>';
  const last = '<main><script>var x=1;</script></main>';
  const doc = edit('page.html', first + '\r\n' + last, pos(1, last.length), pos(1, 0));
  send('format', doc, { selectionOnly: true });
  const selected = await h.next('edit');
  assert.equal(selected.text, first + '\r\n<main>\r\n  <script>var x=1;</script>\r\n</main>');
  h.result(selected);
  send('format', doc, { selectionOnly: false });
  const whole = await h.next('edit');
  assert.equal(whole.version, doc.version);
  assert.match(whole.text, /^<div>\r\n  <section>Hi<\/section>\r\n<\/div>/);
  h.result(whole);
  await h.stop();
});

test('HTML keeps native edits independent of disabled quote completion and disabled HTML5 data', async t => {
  const { h, edit, ask, typed } = await editor(t, {
    'html.autoCreateQuotes': false, 'html.suggest.html5': false, 'html.hover.references': false,
  });
  const doc = edit('page.html', '<arti', pos(0, 5));
  assert.ok(!(await ask('complete', doc)).some(item => item.label === 'article'));
  await ask('documentSymbols', typed('<div title='));
  const tag = typed('<aside>');
  const editTag = await h.next('edit');
  assert.equal(editTag.version, tag.version);
  assert.equal(editTag.text, '<aside></aside>');
  h.result(editTag);
  const hover = await ask('language', tag, { feature: 'hover', position: pos(0, 2) });
  assert.match(hover.markdown, /aside/);
  assert.doesNotMatch(hover.markdown, /MDN Reference/);
  await h.stop();
});
