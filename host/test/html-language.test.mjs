import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project, suggestions } from './helpers.mjs';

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
    return (await h.next(type)).items;
  }
  function typed(text, caret = text.length) {
    const doc = edit('page.html', text, pos(0, caret));
    send('language', doc, { feature: 'htmlAutoInsert', character: text[caret - 1] });
    return doc;
  }
  return { h, edit, send, ask, typed, root: p.root, ...suggestions(h) };
}

test('HTML tag and attribute completion replace partial identifiers and leave a snippet field', async t => {
  const { h, edit, suggest, accept } = await editor(t, { 'html.completion.attributeDefaultValue': 'singlequotes' });
  const text = '🌏 <arti';
  const doc = edit('page.htm', text, pos(0, text.length));
  assert.equal((await h.next('mode')).languageId, 'html');
  const items = await suggest(doc);
  assert.equal(items[0].label, 'article');
  const tag = await accept();
  assert.equal(tag.text, '🌏 <article');
  assert.deepEqual(tag.position, pos(0, tag.text.length));
  h.result(tag, null, false);
  const image = edit('page.htm', '<img al>', pos(0, 7));
  const attrs = await suggest(image);
  const alt = await accept('alt');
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
  const linked = async (line, character) => {
    send('linkedEditing', doc, { position: pos(line, character) });
    return (await h.next('linkedEditing')).ranges;
  };
  assert.deepEqual(await linked(1, 4), [
    { start: pos(1, 3), end: pos(1, 6) }, { start: pos(1, 18), end: pos(1, 21) },
  ]);
  assert.deepEqual((await linked(2, 9)).map(range => range.end), [pos(0, 8), pos(2, 9)]);
  assert.deepEqual(await linked(1, 9), []);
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

test('HTML document and range formatting honor indentation, preserve CRLFs and format scripts too', async t => {
  const { h, send, edit } = await editor(t, { '[html]': { 'editor.tabSize': 2 } });
  const first = '<div><section>Hi</section></div>';
  const last = '<main><script>var x=1;</script></main>';
  const doc = edit('page.html', first + '\r\n' + last, pos(1, last.length), pos(1, 0));
  send('format', doc, { part: true });
  const selected = await h.next('edit');
  assert.equal(selected.text, first + '\r\n<main>\r\n  <script>var x = 1;</script>\r\n</main>');
  h.result(selected);
  send('format', doc, { part: false });
  const whole = await h.next('edit');
  assert.equal(whole.version, doc.version);
  assert.match(whole.text, /^<div>\r\n  <section>Hi<\/section>\r\n<\/div>/);
  h.result(whole);
  await h.stop();
});

test('scripts in a page are formatted like files of their own, with the same settings', async t => {
  const { h, send, edit } = await editor(t, {
    '[html]': { 'editor.tabSize': 2 }, 'javascript.format.semicolons': 'insert',
    'javascript.format.insertSpaceAfterFunctionKeywordForAnonymousFunctions': false,
  });
  const text = '<body>\n<script type="module">\nif(a){\nlet b=1\n}\n</script>\n<script>\nf(function () {});\n</script>\n'
    + '<script type="text/x-data">\n a=1\n</script>\n<script lang="ts">let c:number=1;</script>\n</body>';
  send('format', edit('page.html', text), { part: false });
  const whole = await h.next('edit');
  assert.equal(whole.text, '<body>\n  <script type="module">\n    if (a) {\n      let b = 1;\n    }\n  </script>\n  <script>\n    f(function() { });\n  </script>\n'
    + '  <script type="text/x-data">\n a=1\n</script>\n  <script lang="ts">let c: number = 1;</script>\n</body>');
  h.result(whole);
  await h.stop();
});

test('scripts in a page stay as they are if the settings leave them out', async t => {
  const { h, send, edit } = await editor(t, { '[html]': { 'editor.tabSize': 2 }, 'html.format.unformatted': 'script' });
  send('format', edit('page.html', '<body>\n<script>\nlet  a=1\n</script></body>'), { part: false });
  const whole = await h.next('edit');
  assert.match(whole.text, /\nlet  a=1\n/);
  h.result(whole);
  await h.stop();
});

test('the names of files complete paths in tags and styles of a page', async t => {
  const { h, root, edit, suggest, accept } = await editor(t);
  mkdirSync(join(root, 'media'));
  writeFileSync(join(root, 'media/cat.png'), '');
  writeFileSync(join(root, 'media/main.js'), '');
  const at = async (text, mark = '|') => {
    const doc = edit('page.html', text.replace(mark, ''), pos(0, text.indexOf(mark)));
    return (await suggest(doc)).map(item => item.label);
  };
  assert.deepEqual(await at('<img src="|">'), ['test.js', 'media/']);
  assert.deepEqual(await at('<img src="media/|">'), ['cat.png', 'main.js']);
  assert.deepEqual(await at('<img src="/media/|">'), ['cat.png', 'main.js']);
  const cat = await accept('cat.png');
  assert.equal(cat.text, '<img src="/media/cat.png">');
  h.result(cat);
  assert.deepEqual(await at('<style>a { background: url(media/|) }</style>'), ['cat.png', 'main.js']);
  // Nobody is asked for the files of another computer.
  for (const path of ['//localhost/c$/', 'file://localhost/c$/', 'https://localhost/']) {
    assert.deepEqual(await at(`<img src="${path}|">`), []);
  }
  await h.stop();
});

test('TypeScript tells the colors and the parts of a script in a page', async t => {
  const { h, edit, send, ask } = await editor(t);
  const line = '<script>class A { b(c) { return c + $("a").length; } }</script>';
  const doc = edit('page.html', '<p></p>\n' + line, pos(1, line.indexOf('c +')));
  send('semanticTokens', doc, { start: pos(0, 0), end: pos(1, line.length) });
  const { legend, data } = await h.next('semanticTokens');
  const looks = { '#4EC9B0': 'class', '#D2A8FF': 'function', '#FFA657': 'parameter', '#C9D1D9': 'property' };
  let character = 0;
  const found = [];
  for (let i = 0; i < data.length; i += 5) {
    character = data[i] ? data[i + 1] : character + data[i + 1];
    found.push(line.slice(character, character + data[i + 2]) + ' ' + looks[legend[data[i + 3]].split('/')[2]]);
  }
  assert.deepEqual(found, ['A class', 'b function', 'c parameter', 'c parameter', '$ function', 'length property']);
  const ranges = (await ask('selectionRanges', doc)).map(({ start, end }) => (start.line ? line : '<p></p>\n').slice(start.character, end.line === start.line ? end.character : undefined));
  assert.deepEqual(ranges.slice(0, 4), ['c', 'c + $("a").length', 'return c + $("a").length;', 'b(c) { return c + $("a").length; }']);
  assert.ok(ranges.includes(line));
  await h.stop();
});

test('HTML keeps native edits independent of disabled quote completion and disabled HTML5 data', async t => {
  const { h, edit, ask, typed, suggest } = await editor(t, {
    'html.autoCreateQuotes': false, 'html.suggest.html5': false, 'html.hover.references': false,
  });
  const doc = edit('page.html', '<arti', pos(0, 5));
  assert.ok(!(await suggest(doc)).some(item => item.label === 'article'));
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

const after = (text, part) => text.indexOf(part) + part.length;

test('embedded CSS completions replace only the property or value in the current region', async t => {
  const { h, edit, ask, suggest, accept } = await editor(t);
  const lines = [
    '<p>🌏</p>', '<STYLE>.card { display: gri; }</STYLE>',
    '<div STYLE="font-family: &#x22;&#127793;&#34;; dis" title="dis"></div>',
  ];
  const text = lines.join('\r\n');
  const doc = edit('index.html', text, pos(1, after(lines[1], 'gri')));
  assert.equal((await suggest(doc))[0].label, 'grid');
  const grid = await accept();
  assert.equal(grid.text, text.replace('gri;', 'grid;'));
  h.result(grid);
  const inline = edit('index.html', grid.text, pos(2, after(lines[2], 'dis')));
  const properties = await suggest(inline);
  const display = await accept('display');
  assert.equal(display.text, grid.text.replace('dis" title', 'display: ;" title'));
  const caret = display.text.replaceAll('\r\n', '\n').indexOf(';" title');
  assert.deepEqual(display.tabstops, [{ index: 0, start: caret, end: caret }]);
  h.result(display, null, false);
  const hover = await ask('language', inline, { feature: 'hover', position: pos(1, 20) });
  assert.match(hover.markdown, /type of box/);
  await h.stop();
});

test('stylesheet diagnostics, quick fixes, colors and rename track original inline attribute offsets', async t => {
  const { h, edit, ask, send } = await editor(t, { 'css.lint.unknownProperties': 'error' });
  const style = '<style>:root { --tone: #ff6633; }</style>';
  const inline = '🌱<p style="font-family: &quot;foo&quot;; colr: var(--tone); background: #336699">--tone</p>';
  const text = style + '\r\n' + inline;
  const doc = edit('page.html', text, pos(1, inline.indexOf('colr') + 1));
  const [issue] = (await h.next('diagnostics')).items;
  assert.equal(issue.source, 'css');
  assert.equal(issue.severity, 'error');
  assert.equal(issue.line, 1);
  assert.equal(issue.character, inline.indexOf('colr'));
  const colors = await ask('documentColors', doc);
  assert.deepEqual(colors.map(c => c.range.start), [pos(0, style.indexOf('#')), pos(1, inline.indexOf('#'))]);
  assert.deepEqual(colors[1].color, { red: 0.2, green: 0.4, blue: 0.6, alpha: 1 });
  send('language', doc, { feature: 'codeAction' });
  const fixes = await h.next('codeActionList');
  assert.equal(fixes.items[0].label, "Rename to 'color'");
  h.result(fixes, { index: 0 });
  const fixed = await h.next('edit');
  assert.equal(fixed.text, text.replace('colr', 'color'));
  const current = edit('page.html', fixed.text, pos(1, inline.indexOf('--tone') + 4));
  h.result(fixed);
  assert.deepEqual((await h.next('diagnostics')).items, []);
  const definition = (await ask('language', current, { feature: 'definition' })).links[0];
  assert.equal(definition.targetUri, fileUri(doc.path));
  assert.deepEqual(definition.targetRange.start, pos(0, style.indexOf('--tone')));
  send('language', current, { feature: 'renameSymbol' });
  const rename = await h.next('pick');
  assert.equal(rename.initialValue, '--tone');
  h.result(rename, '--accent');
  const changed = await h.next('edit');
  assert.equal(changed.text, fixed.text.replace('--tone', '--accent').replace('var(--tone)', 'var(--accent)'));
  h.result(changed);
  await h.stop();
});

test('JavaScript definitions, references, highlights and rename span classic scripts and event handlers', async t => {
  const { h, edit, ask, send } = await editor(t);
  const declaration = '<script>function greet(a, b) { return a + b; }</script>';
  const button = '🌱 <button onclick="return event &amp;&amp; greet(1,2)">greet</button>';
  const script = '<script>const label = greet(3,4)</script>';
  const text = [declaration, button, script].join('\r\n');
  const doc = edit('page.html', text, pos(1, after(button, 'gre')));
  const def = (await ask('language', doc, { feature: 'definition' })).links[0];
  assert.deepEqual(def.targetRange.start, pos(0, declaration.indexOf('greet')));
  const expected = [declaration, button, script].map((line, i) => pos(i, line.indexOf('greet')));
  const refs = (await ask('language', doc, { feature: 'references' })).links;
  assert.deepEqual(refs.map(r => r.targetRange.start), expected);
  const highlights = await ask('documentHighlights', doc);
  assert.deepEqual(highlights.map(h => h.start), expected);
  const hover = await ask('language', doc, { feature: 'hover' });
  assert.match(hover.markdown, /function greet\(a: any, b: any\)/);
  assert.deepEqual((await h.next('diagnostics')).items, []);
  send('language', doc, { feature: 'renameSymbol' });
  const rename = await h.next('pick');
  assert.equal(rename.initialValue, 'greet');
  h.result(rename, 'welcome');
  const change = await h.next('edit');
  assert.equal(change.text, text.replaceAll('greet(', 'welcome('));
  h.result(change);
  const call = edit('page.html', change.text, pos(1, after(button.replace('greet', 'welcome'), 'welcome(1,')));
  send('signature', call);
  const help = await h.next('signatures');
  assert.equal(help.activeParameter, 1);
  assert.match(help.signatures[0].label, /welcome\(a: any, b: any\)/);
  await h.stop();
});

test('script completions keep module scopes distinct and expose only the bundled DOM and page declarations', async t => {
  const { h, edit, ask, root, suggest, accept } = await editor(t);
  writeFileSync(join(root, 'app.js'), 'const imported = { secretMember: true };');
  const lines = [
    '<script src="app.js">const unreachable = 100;</script>',
    '<script>const api = { enabled: true }; api.ena</script>',
    '<script type="module">const api = { isolated: 1 }; api.iso</script>',
    '<script type=module>const api = { another: true }; api.ano</script>',
    '<button onclick="document.getEle"></button>',
    '<script type="application/json">const ignored = ;</script>',
  ];
  const text = lines.join('\n');
  for (const [line, prefix, label] of [[1, 'ena', 'enabled'], [2, 'iso', 'isolated'], [3, 'ano', 'another'], [4, 'getEle', 'getElementById']]) {
    const marker = '.' + prefix;
    const doc = edit('page.html', text, pos(line, after(lines[line], marker)));
    const items = await suggest(doc);
    assert.ok(items.some(item => item.label === label));
    const result = await accept(label);
    assert.equal(result.text, text.replace(marker, '.' + label));
    h.result(result, null, false);
  }
  const current = edit('page.html', text, pos(1, after(lines[1], 'api.')));
  const members = (await suggest(current, { trigger: 'character', character: '.' })).map(i => i.label);
  assert.ok(members.includes('enabled'));
  assert.ok(!members.includes('another') && !members.includes('isolated'));
  assert.match((await ask('language', current, { feature: 'hover', position: pos(4, 21) })).markdown, /Document/);
  assert.deepEqual((await h.next('diagnostics')).items, []);
  const other = edit('other.html', '<script>imported.</script>', pos(0, 17));
  assert.ok(!(await suggest(other)).some(i => i.label === 'secretMember'));
  await h.stop();
});

test('embedded validators distinguish inline code from data blocks, comments and skipped resources', async t => {
  const { h, edit } = await editor(t);
  const lines = [
    '<!-- <style>p { colr: red; }</style> -->',
    '<script type="application/ld+json">const bad = ;</script>',
    '<script src="https://example.invalid/test.js">const bad = ;</script>',
    '<style lang="scss">p { colr: red; }</style>',
    '<p title="colr: red" data-onclick="let bad = ;">🌱</p>',
    '<p style="colr: red;"></p>', '<script>const broken = ;</script>',
    '<script type="module">const a = ;</script>',
  ];
  const source = lines.join('\r\n');
  edit('page.html', source);
  const issues = (await h.next('diagnostics')).items;
  assert.deepEqual(issues.map(i => [i.source, i.line, i.character]), [
    ['css', 5, lines[5].indexOf('colr')], ['javascript', 6, lines[6].indexOf(';')], ['javascript', 7, lines[7].indexOf(';')],
  ]);
  edit('page.html', source.replace('colr', 'color'));
  edit('page.html', source.replaceAll('colr', 'color').replaceAll('= ;', '= 42;'));
  assert.deepEqual((await h.next('diagnostics')).items, []);
  await h.stop();
});

test('HTML validation settings leave completions enabled and markup remains outside the embedded ranges', async t => {
  const { h, edit, suggest } = await editor(t, { 'html.validate.styles': false, 'html.validate.scripts': false });
  const text = '<p style="colr:red; dis"></p><script>const x = ;</script><arti';
  const doc = edit('page.html', text, pos(0, after(text, 'dis')));
  assert.equal((await suggest(doc))[0].label, 'display');
  assert.deepEqual((await h.next('diagnostics')).items, []);
  const tag = edit('page.html', text, pos(0, text.length));
  assert.equal((await suggest(tag))[0].label, 'article');
  const empty = edit('page.html', '<p style=""></p>', pos(0, 10));
  assert.ok((await suggest(empty)).some(item => item.label === 'display'));
  await h.stop();
});

test('disabling the bundled script and stylesheet services leaves native HTML assistance active', async t => {
  const { h, edit, suggest } = await editor(t, { 'codeGPUI.css.enabled': false, 'codeGPUI.typescript.enabled': false });
  const source = '<p style="colr:red; dis"></p><script>document.</script><arti';
  const style = edit('page.html', source, pos(0, after(source, 'dis')));
  assert.deepEqual(await suggest(style), []);
  assert.deepEqual((await h.next('diagnostics')).items, []);
  const script = edit('page.html', source, pos(0, after(source, 'document.')));
  assert.deepEqual(await suggest(script), []);
  const tag = edit('page.html', source, pos(0, source.length));
  assert.equal((await suggest(tag))[0].label, 'article');
  await h.stop();
});

test('HTML Outline and folding include actual nested language symbols without synthetic wrappers', async t => {
  const { h, edit, ask } = await editor(t);
  const text = [
    '<main>', '<style>', '.card {', '  color: red;', '}', '</style>',
    '<script>', 'function greet(name) {', ' const local = name;', ' return local;', '}', '</script>',
    '<button onclick="greet(1)" style="color:#123">Hi</button>', '</main>',
  ].join('\r\n');
  const doc = edit('page.html', text);
  const symbols = await ask('documentSymbols', doc);
  assert.deepEqual(symbols.map(s => s.name), ['main', 'style', '.card', 'script', 'greet', 'local', 'button']);
  assert.equal(symbols[2].container, 'main › style');
  assert.equal(symbols[5].container, 'main › script › greet');
  assert.deepEqual(symbols[4].start, pos(7, 9));
  const folds = await ask('foldingRanges', doc);
  assert.ok(folds.some(f => f.start === 2 && f.end === 4));
  assert.ok(folds.some(f => f.start === 7 && f.end === 10));
  await h.stop();
});

test('unfinished inline expressions point at the end of the attribute, never at generated delimiters', async t => {
  const { h, edit } = await editor(t);
  const lines = [
    '<p style="color: " class="text"></p>',
    '<p onclick="let x =" title="test"></p>',
    '<script type="module">let x=</script>',
    '<textarea><script>const bad = ;</script></textarea>',
    '<title><style>p { colr: red; }</style></title>',
  ];
  edit('page.html', lines.join('\r\n'));
  const issues = (await h.next('diagnostics')).items;
  assert.deepEqual(issues.map(i => [i.line, i.character, i.endCharacter]), [
    [0, 17, 17], [1, 19, 19], [2, 28, 28],
  ]);
  await h.stop();
});

test('TypeScript blocks use bundled declarations, remap after markup-only edits and never follow imports', async t => {
  const { h, edit, root, ask } = await editor(t);
  writeFileSync(join(root, 'other.ts'), 'export const privateValue = 1;');
  const lines = [
    '<script type="text/typescript">',
    "import { privateValue } from './other';",
    'function render(label: string) { return document.title + label; }',
    'render(42);',
    '</script>',
  ];
  const text = lines.join('\n');
  const doc = edit('template.html', text, pos(3, 2));
  const [issue] = (await h.next('diagnostics')).items;
  assert.equal(issue.source, 'typescript');
  assert.equal(issue.line, 3);
  assert.equal(issue.character, 7);
  assert.match(issue.message, /not assignable/);
  assert.deepEqual((await ask('language', doc, { feature: 'definition' })).links[0].targetRange.start, pos(2, 9));
  const imports = await ask('language', doc, { feature: 'definition', position: pos(1, 12) });
  assert.ok(imports.links.every(link => link.targetUri === fileUri(doc.path)));
  const updated = edit('template.html', '<header>🌏</header>\n' + text, pos(4, 2));
  assert.deepEqual((await ask('language', updated, { feature: 'definition' })).links[0].targetRange.start, pos(3, 9));
  assert.equal((await h.next('diagnostics')).items[0].line, 4);
  await h.stop();
});

test('public color presentation edits target only the original inline CSS range', async t => {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_HTML: '1' };
  const fixture = join(p.dir, 'query');
  mkdirSync(fixture);
  writeFileSync(join(fixture, 'package.json'), JSON.stringify({
    publisher: 'gpui', name: 'html-colors-test', version: '1.0.0', engines: { vscode: '^1.100.0' },
    activationEvents: ['onCommand:test.htmlColors'], main: './extension.cjs',
  }));
  writeFileSync(join(fixture, 'extension.cjs'), `
    const v = require('vscode');
    exports.activate = ctx => ctx.subscriptions.push(v.commands.registerCommand('test.htmlColors', async () => {
      const doc = v.window.activeTextEditor.document;
      const [item] = await v.commands.executeCommand('vscode.executeDocumentColorProvider', doc.uri);
      const options = { uri: doc.uri, range: item.range };
      const choices = await v.commands.executeCommand('vscode.executeColorPresentationProvider', item.color, options);
      v.window.showInformationMessage(JSON.stringify(choices.map(p => ({
        label: p.label, text: doc.getText(p.textEdit.range), start: p.textEdit.range.start.character,
      }))));
    }));
  `);
  const h = await launch(t, p, fixture);
  const text = '🌱<div style="font-family: &quot;foo&quot;; color:#ff6633">#ff6633</div>';
  h.send({ type: 'document', path: join(p.root, 'template.html'), text, version: 1, languageId: 'html', active: true });
  // The second one says that the language has a provider of its own.
  await h.next('refreshDocumentColors');
  await h.next('refreshDocumentColors');
  h.command('test.htmlColors');
  const options = await h.message();
  assert.ok(options.some(item => item.label.startsWith('rgb')));
  assert.ok(options.every(item => item.text === '#ff6633' && item.start === text.indexOf('#')));
  await h.stop();
});

for (const [disabled, remaining] of [['styles', 'javascript'], ['scripts', 'css']]) {
  test('html.validate.' + disabled + ' suppresses only its own diagnostics', async t => {
    const { h, edit } = await editor(t, { ['html.validate.' + disabled]: false });
    edit('page.html', '<style>p { colr: red; }</style><script>const x = ;</script>');
    assert.deepEqual((await h.next('diagnostics')).items.map(d => d.source), [remaining]);
    await h.stop();
  });
}

test('CSS completion quotes an unquoted attribute without swallowing adjacent markup', async t => {
  const { h, edit, suggest, accept } = await editor(t);
  const text = '<p style=dis title="next">keep</p>';
  const doc = edit('page.html', text, pos(0, after(text, 'dis')));
  const properties = await suggest(doc);
  const change = await accept('display');
  assert.equal(change.text, '<p style="display: ;" title="next">keep</p>');
  assert.equal(change.tabstops[0].start, change.text.indexOf(';'));
  h.result(change);
  await h.stop();
});
