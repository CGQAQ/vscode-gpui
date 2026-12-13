import test from 'node:test';
import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { cpSync, readFileSync, writeFileSync } from 'node:fs';
import { launch, project } from './helpers.mjs';

const fixture = resolve('test/grammar-fixture');
const injection = resolve('test/builtin-injection-fixture');
const source = 'let "😀" <42> /* block\nTODO more */';
const end = { line: 1, character: 12 };
const start = { line: 0, character: 0 };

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
  assert.deepEqual(spans.filter(row => !['comment', 'string'].includes(row[3])),
    [[0, 0, 3, 'keyword'], [0, 10, 2, 'number'], [1, 0, 4, 'function']]);
  const range = await highlight(h, doc, { line: 1, character: 5 }, { line: 1, character: 9 });
  assert.deepEqual(range, [[1, 5, 4, 'comment']]);
  await h.stop();
  const removed = await launch(t, p);
  removed.send(doc);
  assert.deepEqual(await highlight(removed, doc), []);
  await removed.stop();
});

test('grammar queries use active styles, UTF-16 positions and CRLF without losing a code unit', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture, resolve('test/syntax-tokens-fixture'));
  h.send(document(p));
  h.send({ type: 'command', id: 'test.syntax.position', args: [1, 6] });
  assert.deepEqual(await h.message(), [1, 1, 4, 1, 10]);
  h.send({ type: 'command', id: 'test.syntax.full', args: ['let "😀"\r\n<42>', 'Quartz'] });
  const request = await h.next('syntaxTokens');
  assert.deepEqual(request.runs, [[3, 'keyword'], [1, ''], [4, 'string'], [3, ''], [2, 'number'], [1, '']]);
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
  assert.deepEqual(spans, [[0, 0, 6, 'keyword'], [0, 6, 5, 'string'], [0, 11, 3, 'keyword'],
    [0, 14, 5, 'comment'], [0, 19, 5, 'keyword']]);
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
    ['scss', '/* TODO */'],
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
    [[0, 3, 5, 'string'], [0, 8, 5, 'type'], [0, 13, 5, 'comment']]);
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
