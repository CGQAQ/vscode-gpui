import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project, suggestions } from './helpers.mjs';

const pos = (line, character) => ({ line, character });

async function editor(t, settings = {}, ...extensions) {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_CSS: '1' };
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  const h = await launch(t, p, ...extensions);
  assert.equal(h.ready.extensions.length, extensions.length);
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
    return (await h.next(type)).items;
  }
  return { h, edit, send, ask, root: p.root, ...suggestions(h) };
}

test('bundled stylesheets coexist with the other built-ins without changing user extension roots', async t => {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_CSS: '1', CODE_GPUI_BUILTIN_JSON: '1', CODE_GPUI_BUILTIN_TYPESCRIPT: '1' };
  const h = await launch(t, p, resolve('test/fixture'));
  assert.equal(h.ready.extensions.length, 1);
  assert.equal(h.ready.extensions[0].root, 0);
  for (const lang of ['css', 'scss', 'less']) assert.ok(h.ready.languages.includes(lang));
  await h.stop();
});

test('the newest provider of an extension comes first, and the one of the app last', async t => {
  const { h, edit, ask } = await editor(t, {}, resolve('test/provider-order-fixture'));
  const doc = edit('style.css', '.card { display: grid; }', pos(0, 10));
  const { markdown } = await ask('language', doc, { feature: 'hover' });
  assert.match(markdown, /^two\n\n---\n\none\n\n---\n\n.*type of box/is);
  await h.stop();
});

test('CSS property completion replaces a partial UTF-16 identifier, then triggers value suggestions', async t => {
  const { h, edit, ask, suggest, accept } = await editor(t);
  const prefix = '/* 🌿 */ .card { ';
  const doc = edit('style.css', prefix + 'dis }', pos(0, prefix.length + 3));
  assert.equal((await h.next('mode')).languageId, 'css');
  const items = await suggest(doc);
  assert.ok(items.some(i => i.label === 'display'));
  const property = await accept('display');
  assert.equal(property.text, prefix + 'display: ; }');
  // The native editor places the caret at the snippet's $0, before the semicolon.
  const caret = prefix.length + 'display: '.length;
  assert.deepEqual(property.tabstops, [{ index: 0, start: caret, end: caret }]);
  const updated = edit('style.css', property.text, pos(0, caret));
  h.result(property);
  await h.next('triggerSuggest');
  const values = await suggest(updated);
  assert.ok(values.some(i => i.label === 'grid'));
  const grid = await accept('grid');
  assert.equal(grid.text, prefix + 'display: grid; }');
  h.result(grid, null, false);
  const current = edit('style.css', grid.text, pos(0, prefix.length + 2));
  const { markdown } = await ask('language', current, { feature: 'hover' });
  assert.match(markdown, /type of box/i);
  assert.match(markdown, /MDN Reference/);
  assert.doesNotMatch(markdown, /data:image|&nbsp;/);
  await h.stop();
});

for (const [lang, sigil] of [['scss', '$'], ['less', '@']]) {
  test(lang + ' supports local variable navigation, highlight kinds, colors, rename and symbols', async t => {
    const { h, edit, ask, send, root } = await editor(t);
    const name = 'theme.' + lang;
    const variable = sigil + 'tone';
    const line = '  /* 🌿 */ color: ' + variable + ';';
    const source = variable + ': #ff6633;\r\n.card {\r\n' + line + '\r\n}';
    writeFileSync(join(root, name), '/* saved */');
    const doc = edit(name, source, pos(2, line.indexOf(sigil) + 2));
    assert.equal((await h.next('mode')).languageId, lang);
    const symbols = await ask('documentSymbols', doc);
    assert.deepEqual(symbols.map(i => i.name), [variable, '.card']);
    const colors = await ask('documentColors', doc);
    assert.deepEqual(colors[0].color, { red: 1, green: 0.4, blue: 0.2, alpha: 1 });
    assert.deepEqual(colors[0].range.start, pos(0, 7));
    assert.ok((await ask('foldingRanges', doc)).some(item => item.start === 1));
    assert.ok((await ask('selectionRanges', doc)).some(item => item.start.character === line.indexOf(sigil)));
    const def = (await ask('language', doc, { feature: 'definition' })).links[0];
    assert.equal(def.targetUri, fileUri(doc.path));
    assert.deepEqual(def.targetRange.start, pos(0, 0));
    const refs = (await ask('language', doc, { feature: 'references' })).links;
    assert.deepEqual(refs.map(item => item.targetRange.start), [pos(0, 0), pos(2, line.indexOf(sigil))]);
    const highlights = await ask('documentHighlights', doc);
    assert.deepEqual(highlights.map(item => item.kind), [3, 2]);
    send('language', doc, { feature: 'renameSymbol' });
    const prompt = await h.next('pick');
    assert.equal(prompt.initialValue, variable);
    h.result(prompt, sigil + 'accent');
    const renamed = await h.next('edit');
    assert.equal(renamed.version, doc.version);
    assert.equal(renamed.text, source.replaceAll('tone', 'accent'));
    h.result(renamed);
    assert.equal(readFileSync(doc.path, 'utf8'), '/* saved */');
    await h.stop();
  });
}

test('stylesheet diagnostics respect lint severity and quick fixes change just the selected property', async t => {
  const { h, edit, send } = await editor(t, {
    'css.lint.unknownProperties': 'error', 'css.lint.validProperties': ['my-property'],
  });
  const text = '.card { my-property: 1; /* 🌿 */ colr: red; }';
  const doc = edit('typo.css', text, pos(0, text.indexOf('colr') + 2));
  const [diagnostic] = (await h.next('diagnostics')).items;
  assert.equal(diagnostic.path, doc.path);
  assert.equal(diagnostic.character, text.indexOf('colr'));
  assert.equal(diagnostic.severity, 'error');
  assert.match(diagnostic.message, /Unknown property/);
  assert.equal(diagnostic.source, 'css');
  send('language', doc, { feature: 'codeAction' });
  const prompt = await h.next('codeActionList');
  assert.equal(prompt.items[0].label, "Rename to 'color'");
  h.result(prompt, { index: 0 });
  const change = await h.next('edit');
  assert.equal(change.text, text.replace('colr', 'color'));
  edit('typo.css', change.text);
  h.result(change);
  assert.deepEqual((await h.next('diagnostics')).items, []);
  await h.stop();
});

test('Less formatting uses language settings and preserves CRLF and untouched lines', async t => {
  const { h, edit, send } = await editor(t, {
    '[less]': { 'editor.tabSize': 2 }, 'less.format.braceStyle': 'expand',
  });
  const source = '.card{display:grid;}\r\n.info{color:red;}';
  const doc = edit('rules.less', source, pos(1, 2));
  send('format', doc, { part: true });
  const selected = await h.next('edit');
  assert.equal(selected.text, '.card{display:grid;}\r\n.info\r\n{\r\n  color: red;\r\n}');
  h.result(selected);
  send('format', doc, { part: false });
  const whole = await h.next('edit');
  assert.equal(whole.version, doc.version);
  assert.match(whole.text, /^\.card\r\n\{\r\n  display: grid;/);
  h.result(whole);
  await h.stop();
});

test('SCSS completes the typed value first and formats an unsaved stylesheet', async t => {
  const { h, edit, send, suggest, accept } = await editor(t);
  const line = '.card { color: $tone; display: gri; }';
  const source = '$tone: #ff6633;\n' + line;
  const doc = edit('style.scss', source, pos(1, line.indexOf('gri') + 3));
  const items = await suggest(doc);
  assert.equal(items[0].label, 'grid');
  const item = await accept();
  assert.equal(item.text, source.replace('gri', 'grid'));
  const next = edit('style.scss', item.text, item.position);
  h.result(item);
  send('format', next, { part: false });
  const change = await h.next('edit');
  assert.match(change.text, /\n    display: grid;/);
  h.result(change);
  await h.stop();
});

test('stylesheet imports stay inert and cannot supply definitions from another buffer', async t => {
  const { h, root, edit, ask } = await editor(t, { 'scss.validate': false, 'scss.hover.references': false });
  writeFileSync(join(root, 'other.scss'), '$external: purple;');
  edit('other.scss', '$external: orange;');
  await h.next('diagnostics');
  const source = '@import "./other.scss";\n@import url("https://example.invalid/a.css");\n.card { color: $external; }';
  const doc = edit('local.scss', source, pos(2, 18));
  assert.deepEqual((await ask('language', doc, { feature: 'definition' })).links, []);
  assert.deepEqual((await h.next('diagnostics')).items, []);
  const { markdown } = await ask('language', doc, { feature: 'hover', position: pos(2, 9) });
  assert.match(markdown, /color/);
  assert.doesNotMatch(markdown, /MDN Reference/);
  assert.ok(!existsSync(doc.path));
  await h.stop();
});

test('paths in stylesheets are links to files, and have suggestions', async t => {
  const { h, root, edit, ask } = await editor(t);
  mkdirSync(join(root, 'parts/deep'), { recursive: true });
  for (const name of ['parts/_colors.scss', 'parts/base.scss', 'parts/cat.png', 'parts/.hidden']) writeFileSync(join(root, name), '');
  // The first stylesheet starts the extension.
  edit('main.scss', '');
  await h.next('refreshDocumentLinks');
  // A hover on a link says where it goes.
  async function targets(name, source) {
    const doc = edit(name, source), found = [];
    for (const { start } of await ask('documentLinks', doc)) {
      const { markdown } = await ask('language', doc, { feature: 'hover', position: pos(start.line, start.character + 1) });
      found.push(decodeURIComponent(/ · (\S+)/.exec(markdown.replaceAll('\\', ''))?.[1] ?? markdown));
    }
    return found;
  }
  const file = name => decodeURIComponent(fileUri(join(root, name)));
  // A module of Sass itself is no file. A part can leave out its mark and ending.
  assert.deepEqual(await targets('main.scss', '@use "sass:math";\n@use "parts/colors";\n@forward "./parts/base";\n'
    + '@import url("https://example.org/a.css");\n.a { background: url(/parts/cat.png); }'),
  [file('parts/_colors.scss'), file('parts/base.scss'), 'https://example.org/a.css', file('parts/cat.png')]);
  assert.deepEqual(await targets('main.less', '@import (reference) "parts/base";\n.a { background: url("data:image/png;base64,AA"); }'), [file('parts/base')]);
  assert.deepEqual(await targets('parts/deep/main.css', '@import "../base.css";'), [file('parts/base.css')]);

  for (const [name, source, wanted] of [
    ['main.css', '.a { background: url(./parts/|) }', ['_colors.scss', 'base.scss', 'cat.png', 'deep/']],
    ['main.css', '.a { background: url(/|) }', ['parts/']],
    ['main.scss', '@use "parts/|";', ['_colors.scss', 'base.scss']],
  ]) {
    const at = pos(0, source.indexOf('|')), doc = edit(name, source.replace('|', ''), at);
    h.send({ type: 'complete', session: 500, path: doc.path, version: doc.version, position: at, anchor: at });
    const labels = (await h.next('completions')).items.map(item => item.label);
    assert.deepEqual(wanted.filter(label => !labels.includes(label)), [], labels.join());
    assert.ok(!labels.includes('.hidden'));
  }
  await h.stop();
});

test('paths in a stylesheet lead to files, and their names complete them', async t => {
  const { h, root, edit, ask, suggest, accept } = await editor(t);
  mkdirSync(join(root, 'media/more'), { recursive: true });
  writeFileSync(join(root, 'media/cat.png'), '');
  const text = '@import "http://example.invalid/a.css";\n.a { background: url("media/") }';
  const doc = edit('page.css', text, pos(1, 28));
  assert.deepEqual((await suggest(doc)).map(item => item.label), ['cat.png', 'more/']);
  const cat = await accept('cat.png');
  assert.equal(cat.text, text.replace('media/', 'media/cat.png'));
  h.result(cat);
  const links = await ask('documentLinks', edit('page.css', cat.text));
  assert.deepEqual(links.map(link => link.start), [pos(0, 8), pos(1, 21)]);
  await h.stop();
});

test('JSON and CSS diagnostics are isolated across corrections, rapid edits and closing a document', async t => {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_JSON: '1', CODE_GPUI_BUILTIN_CSS: '1' };
  const h = await launch(t, p);
  const update = (name, text, version) => h.send({
    type: 'document', path: join(p.root, name), text, version, languageId: 'plaintext', dirty: true, active: true,
  });
  const sources = async () => [...new Set((await h.next('diagnostics')).items.map(item => item.source))].sort();
  update('config.json', '{"x": }', 1);
  assert.deepEqual(await sources(), ['json']);
  update('app.css', '.box { colr: red; }', 2);
  assert.deepEqual(await sources(), ['css', 'json']);
  update('app.css', '.box { color: red; }', 3);
  assert.deepEqual(await sources(), ['json']);
  update('app.css', '.box { display: }', 4);
  update('app.css', '.box { color: purple; }', 5);
  assert.deepEqual(await sources(), ['json']);
  update('app.css', '.box { colr: purple; }', 6);
  assert.deepEqual(await sources(), ['css', 'json']);
  h.send({ type: 'close', path: join(p.root, 'app.css') });
  assert.deepEqual(await sources(), ['json']);
  update('config.json', '{}', 7);
  assert.deepEqual(await sources(), []);
  await h.stop();
});

test('CSS custom properties navigate locally and completion options are isolated from SCSS', async t => {
  const { h, edit, ask, suggest, accept } = await editor(t, {
    'css.completion.completePropertyWithSemicolon': false,
    'css.completion.triggerPropertyValueCompletion': false,
  });
  const source = ':root { --tone: red; }\n.card { color: var(--tone); }';
  const doc = edit('style.css', source, pos(1, 22));
  const def = (await ask('language', doc, { feature: 'definition' })).links[0];
  assert.deepEqual(def.targetRange, { start: pos(0, 8), end: pos(0, 14) });
  for (const extension of ['css', 'scss']) {
    const target = edit('style.' + extension, '.card { dis }', pos(0, 11));
    const choices = await suggest(target);
    assert.equal(choices[0].label, 'display');
    const change = await accept();
    assert.equal(change.text, extension === 'css' ? '.card { display:  }' : '.card { display: ; }');
    h.result(change, null, false);
  }
  await h.stop();
});
