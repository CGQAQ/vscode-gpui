import test from 'node:test';
import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { cpSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { launch, project } from './helpers.mjs';

const fixture = resolve('test/grammar-fixture');
const injection = resolve('test/builtin-injection-fixture');
const scopeTheme = resolve('test/scope-theme-fixture');
const source = 'let "😀" <42> /* block\nTODO more */';
const end = { line: 1, character: 12 };
const start = { line: 0, character: 0 };
// How the first theme paints a few roles.
const color = Object.fromEntries(Object.entries({
  keyword: '#C586C0', number: '#B5CEA8', function: '#D2A8FF', string: '#A5D6FF', comment: '#8B949E', plain: '#D4D4D4',
}).map(([role, value]) => [role, '@tm/0/' + value]));

function document(p, languageId = 'quartz', text = source) {
  return { type: 'document', languageId, path: resolve(p.root, 'tokens.js'),
    active: true, explicitLanguage: true, text, version: 1, dirty: true };
}

async function highlight(h, doc, from = start, to = end) {
  h.send({ type: 'semanticTokens', path: doc.path, version: 1, session: 1, start: from, end: to });
  const { legend, data } = await h.next('semanticTokens');
  let line = 0, column = 0;
  const result = [];
  for (let i = 0; i < data.length; i += 5) {
    line += data[i];
    column = (data[i] ? 0 : column) + data[i + 1];
    result.push([line, column, data[i + 2], legend[data[i + 3]]]);
  }
  return result;
}

test('grammar-only extensions supply native tokens with embedded scopes, injection and multiline state', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const doc = document(p);
  h.send(doc);
  assert.equal((await h.next('refreshSemanticTokens')).enabled, true);
  const spans = await highlight(h, doc);
  assert.deepEqual(spans.filter(row => ![color.comment, color.string, color.plain].includes(row[3])),
    [[0, 0, 3, color.keyword], [0, 10, 2, color.number], [1, 0, 4, color.function]]);
  const range = await highlight(h, doc, { line: 1, character: 5 }, { line: 1, character: 9 });
  assert.deepEqual(range, [[1, 5, 4, color.comment]]);
  await h.stop();
  const removed = await launch(t, p);
  removed.send(doc);
  assert.deepEqual(await highlight(removed, doc), []);
  await removed.stop();
});

test('a grammar tells where brackets have no partner', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test/bracket-fixture'));
  await h.next('refreshUnpairedBrackets');
  const ask = async (doc, view) => {
    h.send({ type: 'unpairedBrackets', path: doc.path, version: doc.version, session: 1, view });
    return (await h.next('unpairedBrackets')).items;
  };
  const text = "a (<< ) 😀\n( >>)\n'(' note: )\n[> ( # )";
  const doc = document(p, 'nut', text);
  h.send(doc);
  // A string on two lines, a text that is code in spite of its scope, one that
  // is a comment in spite of its own, an operator and a comment.
  assert.deepEqual(await ask(doc, 1), [0, 3, 10, 1, 0, 4, 2, 4, 11, 3, 0, 2, 3, 5, 8]);
  assert.equal(await ask({ ...doc, version: 7 }, 1), undefined);
  // Packages of the editor say something, too.
  const shell = document(p, 'csharp', 'f(a << 2, $"{b(1)} (");');
  shell.path = resolve(p.root, 'a.cs');
  h.send(shell);
  const items = await ask(shell, 2);
  const hidden = at => items.some((_, i) => i % 3 === 1 && items[i] <= at && at < items[i + 1]);
  assert.deepEqual([1, 5, 14, 19].map(hidden), [false, true, false, true]);
  const unknown = document(p, 'plaintext', '(');
  unknown.path = resolve(p.root, 'a.txt');
  h.send(unknown);
  assert.equal(await ask(unknown, 3), undefined);
  await h.stop();
});

test('text that no rule of the theme fits has the usual color', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const clojure = document(p, 'clojure', '(def a :b)');
  h.send(clojure);
  h.send({ type: 'colorTheme', id: 'Dark+', kind: 'dark' });
  const [a, b] = ['def', ':b'].map(part => clojure.text.indexOf(part));
  const spans = await highlight(h, clojure, start, { line: 0, character: 10 });
  assert.ok(spans.some(row => row[1] === a), 'a keyword has a color');
  assert.equal(spans.find(row => row[1] <= b && row[1] + row[2] > b), undefined);
  // The window has colored this one with the parser for CSS.
  const less = document(p, 'less', 'a { --c: (4 * var(--b)); }');
  less.path = resolve(p.root, 'a.less');
  h.send(less);
  const colors = await highlight(h, less, start, { line: 0, character: less.text.length });
  const at = less.text.indexOf('var');
  assert.equal(colors.find(row => row[1] <= at && row[1] + row[2] > at)[3], '@tm/0/text');
  assert.ok(colors.every(row => less.text.slice(row[1], row[1] + row[2]).trim()));
  await h.stop();
});

test('a very long line stays plain and leaves the colors of others', async t => {
  const p = project(t);
  mkdirSync(resolve(p.root, '.vscode'));
  writeFileSync(resolve(p.root, '.vscode/settings.json'), JSON.stringify({
    'editor.maxTokenizationLineLength': 100, '[quartz]': { 'editor.maxTokenizationLineLength': 200 },
  }));
  const h = await launch(t, p, fixture);
  const line = 'let <42>', shorter = line.padEnd(199), long = line.padEnd(200);
  const doc = document(p, 'quartz', [line, shorter, long, line].join('\n'));
  h.send(doc);
  const spans = await highlight(h, doc, start, { line: 3, character: 8 });
  const colors = row => [[row, 0, 3, color.keyword], [row, 5, 2, color.number]];
  const marked = spans => spans.filter(row => row[3] !== color.plain);
  assert.deepEqual(marked(spans), [0, 1, 3].flatMap(colors));
  await h.stop();
  // The usual limit.
  const other = await launch(t, project(t), fixture);
  const last = { ...doc, text: ['x'.repeat(20_000), line].join('\n') };
  other.send(last);
  assert.deepEqual(marked(await highlight(other, last, start, { line: 1, character: 8 })), colors(1));
  await other.stop();
});

test('grammar queries use active styles, UTF-16 positions and CRLF without losing a code unit', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture, resolve('test/syntax-tokens-fixture'));
  h.send(document(p));
  h.send({ type: 'command', id: 'test.syntax.position', args: [1, 6] });
  assert.deepEqual(await h.message(), [1, 1, 4, 1, 10]);
  h.send({ type: 'command', id: 'test.syntax.full', args: ['let "😀"\r\n<42>', 'Quartz'] });
  const request = await h.next('syntaxTokens');
  assert.deepEqual(request.runs, [[3, color.keyword], [1, ''], [4, color.string],
    [2, ''], [1, color.plain], [2, color.number], [1, color.plain]]);
  const palette = { tokens: [{ length: 14, foreground: 1, fontStyle: 0 }], colorMap: ['', '#123456ff'] };
  h.result(request, palette);
  assert.deepEqual(await h.message(), palette);
  await h.stop();
});

test('contributed bases preempt built-in fallback and semantic tokens override their syntax', async t => {
  const p = project(t), root = resolve(p.dir, 'syntax');
  cpSync(fixture, root, { recursive: true });
  const manifest = JSON.parse(readFileSync(resolve(root, 'package.json')));
  manifest.contributes.grammars[0].language = 'javascript';
  writeFileSync(resolve(root, 'package.json'), JSON.stringify(manifest));
  writeFileSync(resolve(root, 'quartz.json'), JSON.stringify({ scopeName: 'source.quartz',
    patterns: [{ name: 'keyword.control', match: '.+' }] }));
  const h = await launch(t, p, root, injection, resolve('test/semantic-fixture'));
  const doc = document(p, 'javascript', 'const value = scale(42);\n');
  h.send(doc);
  const spans = await highlight(h, doc, start, { line: 1, character: 0 });
  assert.deepEqual(spans, [[0, 0, 6, color.keyword], [0, 6, 5, color.string], [0, 11, 3, color.keyword],
    [0, 14, 5, color.comment], [0, 19, 5, color.keyword]]);
  await h.stop();
});

test('TextMate resolves included rules, parents, inherited foreground and font resets in a live editor', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture, scopeTheme, resolve('test/syntax-tokens-fixture'));
  const doc = document(p);
  h.send(doc);
  const { items: [theme] } = await h.next('themes');
  // Qualified selectors do not leak into the flat role palette.
  assert.deepEqual(theme.tokens, {});
  assert.equal((await h.next('refreshSemanticTokens')).enabled, true);
  h.send({ type: 'colorTheme', id: theme.id, kind: theme.kind });
  assert.equal((await h.next('refreshSemanticTokens')).enabled, true);
  const spans = await highlight(h, doc);
  assert.deepEqual(spans.find(row => row[1] === 5), [0, 5, 2, '@tm/0/#FF55DD']);
  assert.deepEqual(spans.find(row => row[1] === 10 && !row[0]), [0, 10, 2, '@tm/2/#55CC33']);
  assert.deepEqual(spans.filter(row => row[0] === 1), [
    [1, 0, 4, '@tm/0/#00BBFF'], [1, 4, 6, '@tm/4/#C87766'], [1, 10, 2, '@tm/4/#C87766'],
  ]);
  h.send({ type: 'command', id: 'test.syntax.full', args: ['<42>\r\n"😀"', 'Quartz'] });
  const req = await h.next('syntaxTokens');
  assert.deepEqual(req.runs, [[1, '@tm/1/#55CC33'], [2, '@tm/2/#55CC33'], [1, '@tm/1/#55CC33'],
    [2, ''], [4, '@tm/0/#FF55DD']]);
  h.result(req, null);
  await h.message();
  h.send({ type: 'colorTheme', id: 'Dark 2026', kind: 'dark' });
  await h.next('refreshSemanticTokens');
  assert.deepEqual((await highlight(h, doc)).find(row => row[1] === 5), [0, 5, 2, color.string]);
  await h.stop();
});

test('built-in syntax responds to a theme without any contributed grammar and releases the overlay', async t => {
  const p = project(t);
  const h = await launch(t, p, scopeTheme);
  const text = 'void"hello"; 12345; /* TODO */';
  const doc = document(p, 'javascript', text);
  const to = { line: 0, character: text.length };
  h.send(doc);
  h.send({ type: 'colorTheme', id: 'Nested Scopes', kind: 'dark' });
  assert.equal((await h.next('refreshSemanticTokens')).enabled, true);
  const spans = await highlight(h, doc, start, to);
  assert.deepEqual(spans.find(row => row[1] === 5), [0, 5, 5, '@tm/0/#FF55DD']);
  assert.deepEqual(spans.find(row => row[1] === 13), [0, 13, 5, '@tm/0/#55CC33']);
  assert.ok(spans.every(row => row[1] >= 4));
  h.send({ type: 'colorTheme', id: 'Dark 2026', kind: 'dark' });
  await h.next('refreshSemanticTokens');
  assert.deepEqual(await highlight(h, doc, start, to), []);
  await h.stop();
});

test('an active built-in injection can match an immediate-parent selector', async t => {
  const p = project(t);
  const h = await launch(t, p, injection, scopeTheme);
  const text = 'void"hello"; 12345; /* TODO */';
  const doc = document(p, 'javascript', text);
  h.send(doc);
  h.send({ type: 'colorTheme', id: 'Nested Scopes', kind: 'dark' });
  const spans = await highlight(h, doc, start, { line: 0, character: text.length });
  assert.deepEqual(spans.find(row => row[1] === 23), [0, 23, 4, '@tm/0/#00BBFF']);
  await h.stop();
});

test('scoped workspace settings override the selected theme and a live reset restores its colors', async t => {
  const p = project(t);
  mkdirSync(resolve(p.root, '.vscode'));
  const path = resolve(p.root, '.vscode/settings.json');
  const rule = foreground => ({ scope: 'source.quartz string.quoted', settings: { foreground } });
  writeFileSync(path, JSON.stringify({
    'workbench.colorTheme': 'Nested Scopes',
    'editor.tokenColorCustomizations': {
      keywords: { foreground: '#00f', fontStyle: 'bold italic' },
      textMateRules: [rule('#ff0000')],
      '[Other][Nested*]': { textMateRules: [rule('#004488')] },
      '[Dark 2026]': { textMateRules: [rule('#cc1122')] },
    },
  }));
  const h = await launch(t, p, fixture, scopeTheme);
  const doc = document(p);
  h.send(doc);
  await h.next('refreshSemanticTokens');
  await h.next('refreshSemanticTokens');
  const spans = await highlight(h, doc);
  assert.deepEqual(spans[0], [0, 0, 3, '@tm/3/#0000FF']);
  assert.deepEqual(spans.find(row => row[1] === 5), [0, 5, 2, '@tm/0/#004488']);
  writeFileSync(path, JSON.stringify({ 'workbench.colorTheme': 'Nested Scopes' }));
  await h.next('refreshSemanticTokens');
  assert.deepEqual((await highlight(h, doc)).find(row => row[1] === 5), [0, 5, 2, '@tm/0/#FF55DD']);
  await h.stop();
});

test('semantic tokens split themed runs while retaining both adjacent styles and UTF-16 columns', async t => {
  const p = project(t);
  const h = await launch(t, p, scopeTheme, resolve('test/semantic-fixture'));
  const text = '"😀value and scale!"';
  const doc = document(p, 'javascript', text);
  h.send(doc);
  h.send({ type: 'colorTheme', id: 'Nested Scopes', kind: 'dark' });
  assert.deepEqual(await highlight(h, doc, { line: 0, character: 1 }, { line: 0, character: 19 }), [
    [0, 1, 2, '@tm/0/#FF55DD'], [0, 3, 5, 'string'], [0, 8, 5, '@tm/0/#FF55DD'],
    [0, 13, 5, 'comment'], [0, 18, 1, '@tm/0/#FF55DD'],
  ]);
  await h.stop();
});

test('a grammar path outside the extension falls back without loading its patterns', async t => {
  const p = project(t), root = resolve(p.dir, 'syntax');
  cpSync(fixture, root, { recursive: true });
  const manifest = JSON.parse(readFileSync(resolve(root, 'package.json')));
  cpSync(resolve(root, 'quartz.json'), resolve(p.dir, 'outside.json'));
  manifest.contributes.grammars[0].path = '../outside.json';
  writeFileSync(resolve(root, 'package.json'), JSON.stringify(manifest));
  const h = await launch(t, p, root, resolve('test/syntax-tokens-fixture'));
  h.send(document(p));
  assert.deepEqual(await highlight(h, document(p)), []);
  h.send({ type: 'command', id: 'test.syntax.full', args: ['let', 'quartz'] });
  const request = await h.next('syntaxTokens');
  assert.equal(request.runs, undefined);
  h.result(request, null);
  assert.deepEqual(await h.message(), { tokens: [{ length: 3, foreground: 0, fontStyle: 0 }], colorMap: [''] });
  await h.stop();
});

test('injection-only extension targets built-in comment scopes, including derived and multiline grammars', async t => {
  const p = project(t);
  const h = await launch(t, p, injection);
  assert.equal((await h.next('refreshSemanticTokens')).enabled, true);
  for (const [language, text] of [
    ['javascript', 'const x = "TODO"; // 😀 TODO'],
    ['javascriptreact', 'const el = <a>TODO</a>; // TODO'],
    ['typescript', 'const n: string = "TODO"; /* TODO */'],
    ['typescriptreact', 'const el = <i>TODO</i>; // TODO'],
    ['python', 'value = "TODO" # TODO'],
    ['rust', 'let x = "TODO"; /* TODO */'],
    ['css', '/* TODO */'],
  ]) {
    const doc = document(p, language, text);
    doc.path = resolve(p.root, language + '.txt');
    h.send(doc);
    const spans = await highlight(h, doc, start, { line: 0, character: text.length });
    assert.deepEqual(spans, [[0, text.lastIndexOf('TODO'), 4, 'function']], language);
  }
  const doc = document(p, 'javascript', '/* start\n😀 TODO more */');
  h.send(doc);
  assert.deepEqual(await highlight(h, doc, { line: 1, character: 4 }, { line: 1, character: 6 }),
    [[1, 4, 2, 'function']]);
  // A language that has all of its colors from a grammar.
  const styles = document(p, 'scss', '/* TODO */');
  h.send(styles);
  assert.deepEqual(await highlight(h, styles, start, { line: 0, character: 10 }),
    [[0, 0, 2, color.comment], [0, 2, 1, color.comment], [0, 3, 4, color.function], [0, 7, 1, color.comment], [0, 8, 2, color.comment]]);
  await h.stop();
  const removed = await launch(t, p);
  removed.send(doc);
  assert.deepEqual(await highlight(removed, doc), []);
  await removed.stop();
});

test('syntax APIs expose injected JS ranges and preserve native fallback for unrelated or unmatched input', async t => {
  const p = project(t);
  const h = await launch(t, p, injection, resolve('test/syntax-tokens-fixture'));
  const source = 'const msg = "TODO";\r\n// 😀 TODO';
  const doc = document(p, 'javascript', source);
  h.send(doc);
  h.send({ type: 'command', id: 'test.syntax.position', args: [1, 7] });
  assert.deepEqual(await h.message(), [1, 1, 6, 1, 10]);
  for (const [language, text, matches] of [
    ['js', source, true],
    ['js', 'const value = "TODO";', false],
    ['jsonc', '// TODO', false],
  ]) {
    h.send({ type: 'command', id: 'test.syntax.full', args: [text, language] });
    const request = await h.next('syntaxTokens');
    if (matches) {
      assert.equal(request.runs.reduce((n, [len]) => n + len, 0), text.length);
      assert.deepEqual(request.runs.at(-1), [4, 'function']);
    } else {
      assert.equal(request.runs, undefined);
    }
    h.result(request, null);
    await h.message();
  }
  await h.stop();
});

test('semantic tokens override injected runs and native syntax keeps surrounding text', async t => {
  const p = project(t), root = resolve(p.dir, 'injection');
  cpSync(injection, root, { recursive: true });
  writeFileSync(resolve(root, 'remark.json'), JSON.stringify({
    scopeName: 'injection.gpui.remark', injectionSelector: 'L:comment',
    patterns: [{ name: 'entity.name.type.gpui', match: 'value and scale' }],
  }));
  const h = await launch(t, p, root, resolve('test/semantic-fixture'));
  const text = '// value and scale here';
  const doc = document(p, 'javascript', text);
  h.send(doc);
  assert.deepEqual(await highlight(h, doc, start, { line: 0, character: text.length }),
    [[0, 3, 5, color.string], [0, 8, 5, 'type'], [0, 13, 5, color.comment]]);
  await h.stop();
});

test('unreadable injection paths never replace built-in highlighting', async t => {
  const p = project(t), root = resolve(p.dir, 'injection');
  cpSync(injection, root, { recursive: true });
  const manifest = JSON.parse(readFileSync(resolve(root, 'package.json')));
  cpSync(resolve(root, 'remark.json'), resolve(p.dir, 'outside.json'));
  manifest.contributes.grammars[0].path = '../outside.json';
  writeFileSync(resolve(root, 'package.json'), JSON.stringify(manifest));
  const h = await launch(t, p, root);
  const text = 'const x = 123; // TODO';
  const doc = document(p, 'javascript', text);
  h.send(doc);
  assert.deepEqual(await highlight(h, doc, start, { line: 0, character: text.length }), []);
  await h.stop();
});

test('text grammar targets resolve the pinned HTML and Markdown grammar includes', async t => {
  const p = project(t), root = resolve(p.dir, 'injection');
  cpSync(injection, root, { recursive: true });
  const manifest = JSON.parse(readFileSync(resolve(root, 'package.json')));
  manifest.contributes.grammars[0].injectTo = ['text.html'];
  writeFileSync(resolve(root, 'package.json'), JSON.stringify(manifest));
  writeFileSync(resolve(root, 'remark.json'), JSON.stringify({
    scopeName: 'injection.gpui.remark', injectionSelector: 'L:text.html',
    patterns: [{ name: 'entity.name.function.gpui', match: 'MARKED' }],
  }));
  const h = await launch(t, p, root);
  for (const [language, text] of [['html', '<p>MARKED</p>'], ['markdown', 'Hello MARKED world']]) {
    const doc = document(p, language, text);
    doc.path = resolve(p.root, 'test.' + language);
    h.send(doc);
    assert.deepEqual(await highlight(h, doc, start, { line: 0, character: text.length }),
      [[0, text.indexOf('MARKED'), 6, 'function']], language);
  }
  await h.stop();
});
