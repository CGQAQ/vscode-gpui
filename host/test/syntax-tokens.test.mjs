import assert from 'node:assert/strict';
import { cpSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

const fixture = resolve('test/syntax-tokens-fixture');
const sample = 'const face = "😀";\n// note\nconst ok = /face+/gi;\n';
const run = (length, foreground = 0, fontStyle = 0) => ({ length, foreground, fontStyle });
const plain = length => ({ tokens: length ? [run(length)] : [], colorMap: [''] });
const palette = ['', '#ff9944ff', '#aabbcc80'];
const token = (type, line, start, end) => ({
  type, range: { startLineNumber: line + 1, startColumn: start + 1, endLineNumber: line + 1, endColumn: end + 1 },
});

async function setup(t, { text = sample, notebook = false, denied = false } = {}) {
  const p = project(t);
  let extension = fixture;
  if (denied) {
    extension = join(p.dir, 'denied');
    cpSync(fixture, extension, { recursive: true });
    const file = join(extension, 'package.json');
    const manifest = JSON.parse(readFileSync(file, 'utf8'));
    delete manifest.enabledApiProposals;
    writeFileSync(file, JSON.stringify(manifest));
  }
  const h = await launch(t, p, extension, ...(notebook ? ['../examples/notebook-extension'] : []));
  const doc = { type: 'document', path: p.path, version: 7, text, active: true, dirty: true,
    languageId: 'javascript', explicitLanguage: true };
  if (text !== null) h.send(doc);
  const command = (name, ...args) => h.send({ type: 'command', id: 'test.syntax.' + name, args });
  const next = async (source, language, position) => {
    const req = await h.next('syntaxTokens');
    assert.equal(req.source, source);
    assert.equal(req.language, language);
    assert.deepEqual(req.position, position);
    return req;
  };
  return { h, doc, command, next, p };
}

test('a real editor command uses dense syntax highlighting and typed token ranges for one live JS document', async t => {
  const { h, command, next } = await setup(t);
  command('smoke');
  const request = await next(sample, 'javascript');
  const tokens = sample.trimEnd().split('\n').flatMap(line => [run(line.length, 1), run(1)]);
  h.result(request, { tokens, colorMap: palette });
  for (const [line, character, type, from, to] of [[0, 14, 2, 13, 17], [1, 3, 1, 0, 7], [2, 13, 3, 11, 20]]) {
    h.result(await next(sample, 'javascript', { line, character }), token(type, line, from, to));
  }
  assert.equal((await h.next('message')).text, 'Syntax OK 2,1,3');
  await h.stop();
});

test('full highlighting resolves language aliases and preserves CRLF, UTF-16 lengths, palette and style bits', async t => {
  const { h, command, next } = await setup(t, { text: null });
  const source = 'a😀\r\n// b';
  const value = { tokens: [run(3, 1, 3), run(1), run(1), run(4, 2, 12)], colorMap: palette };
  for (const [name, language] of [['JavaScript', 'javascript'], ['js', 'javascript'], ['Fixture Language', 'fixture-lang']]) {
    command('full', source, name);
    h.result(await next(source, language), value);
    assert.deepEqual(await h.message(), value);
  }
  await h.stop();
});

test('unknown grammars and malformed highlighting replies degrade to one unstyled run', async t => {
  const { h, command, next } = await setup(t);
  const source = 'a😀b';
  command('full', source, 'missing-grammar');
  h.result(await next(source, 'missing-grammar'), null);
  assert.deepEqual(await h.message(), plain(4));
  for (const value of [
    {}, { tokens: [run(4, 1)], colorMap: ['', 'invalid'] },
    { tokens: [run(4, 3)], colorMap: palette }, { tokens: [run(4, 1, 16)], colorMap: palette },
    { tokens: [run(3, 1)], colorMap: palette }, { tokens: [run(0), run(4, 1)], colorMap: palette },
    { tokens: [run(2, 1), run(2, 2)], colorMap: palette }, // Split surrogate.
  ]) {
    command('full', source, 'javascript');
    h.result(await next(source, 'javascript'), value);
    assert.deepEqual(await h.message(), plain(4));
  }
  await h.stop();
});

test('empty, malformed and oversized sources skip native work while retaining UTF-16 coverage', async t => {
  const { h, command } = await setup(t, { text: null });
  command('full', '', 'javascript');
  assert.deepEqual(await h.message(), plain(0));
  command('full', '\ud800', 'javascript');
  assert.deepEqual(await h.message(), plain(1));
  const count = 512 * 1024 + 1;
  command('full', '😀', 'javascript', count);
  assert.deepEqual(await h.message(), plain(count * 2));
  assert.ok(!h.pendingTypes().includes('syntaxTokens'));
  await h.stop();
});

test('oversized palettes and token arrays cannot leak partial syntax results', async t => {
  const { h, command, next } = await setup(t);
  command('full', 'a', 'javascript');
  h.result(await next('a', 'javascript'), {
    tokens: [run(1, 1)], colorMap: ['', ...Array(1024).fill('#112233ff')],
  });
  assert.deepEqual(await h.message(), plain(1));
  const count = 50001;
  command('full', 'a', 'javascript', count);
  h.result(await next('a'.repeat(count), 'javascript'), {
    tokens: Array(count).fill(run(1, 1)), colorMap: palette,
  });
  assert.deepEqual(await h.message(), plain(count));
  await h.stop();
});

test('invalid token ranges and unavailable syntax data use the pinned word or empty fallback', async t => {
  const { h, doc, command, next } = await setup(t, { text: 'alpha 😀 beta\r\n' });
  for (const value of [null, {}, token(9, 0, 0, 5), token(1, 0, 9, 13),
    token(2, 0, 0, 7), token(1, 0, 0, 20), token(2, 0, 4, 1)]) {
    command('position', 0, 2);
    h.result(await next(doc.text, 'javascript', { line: 0, character: 2 }), value);
    assert.deepEqual(await h.message(), [0, 0, 0, 0, 5]);
  }
  command('position', 1, 0);
  h.result(await next(doc.text, 'javascript', { line: 1, character: 0 }), null);
  assert.deepEqual(await h.message(), [0, 1, 0, 1, 0]);
  command('position', 0, 7); // Inside the emoji.
  assert.equal((await h.message())[0], 0);
  assert.ok(!h.pendingTypes().includes('syntaxTokens'));
  await h.stop();
});

test('edits and model closure invalidate pending tokens without reopening files', async t => {
  const { h, doc, command, next } = await setup(t, { text: 'alpha' });
  command('position', 0, 2, 'retain');
  const pending = await next(doc.text, 'javascript', { line: 0, character: 2 });
  h.send({ ...doc, text: 'changed', version: 8 });
  h.result(pending, token(1, 0, 0, 5));
  assert.deepEqual(await h.message(), [0, 0, 0, 0, 7]);
  command('position', 0, 1);
  const closing = await next('changed', 'javascript', { line: 0, character: 1 });
  h.send({ type: 'close', path: doc.path });
  h.result(closing, token(2, 0, 0, 7));
  assert.deepEqual(await h.message(), [0, 0, 0, 0, 7]);
  command('position', 0, 1, 'closed');
  assert.deepEqual(await h.message(), [0, 0, 0, 0, 7]);
  assert.ok(!h.pendingTypes().some(type => type === 'syntaxTokens' || type === 'open'));
  await h.stop();
});

test('provider documents and local diff snapshots use the correct read-only model', async t => {
  const { h, p, command, next } = await setup(t, { text: null });
  const modified = fileUri(p.path);
  const tab = { kind: 'diff', title: 'Compare', id: 'comparison', original: 'base:/old.js', modified, diffVersion: 3 };
  h.send({ type: 'diffDocument', tabId: tab.id, modified, version: tab.diffVersion, text: '"diff"' });
  h.send({ type: 'tabs', active: 0, tabs: [tab] });
  command('position', 0, 3);
  h.result(await next('"diff"', 'javascript', { line: 0, character: 3 }), token(2, 0, 0, 6));
  assert.deepEqual(await h.message(), [2, 0, 0, 0, 6]);
  command('position', 0, 3, 'virtual');
  h.result(await next('// virtual', 'fixture-lang', { line: 0, character: 3 }), token(1, 0, 0, 10));
  assert.deepEqual(await h.message(), [1, 0, 0, 0, 10]);
  assert.ok(!h.pendingTypes().includes('open'));
  await h.stop();
});

test('notebook tokens follow cell identity and edited source', async t => {
  const { h, p, command, next } = await setup(t, { text: null, notebook: true });
  const path = join(p.root, 'tokens.gpnb');
  writeFileSync(path, JSON.stringify({ cells: [{ language: 'javascript', text: '// cell' }] }));
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { id } } = await h.next('notebook');
  command('position', 0, 3, 'cell');
  const pending = await next('// cell', 'javascript', { line: 0, character: 3 });
  h.send({ type: 'notebook', op: 'text', id, handle: 0, text: '"changed"' });
  h.result(pending, token(1, 0, 0, 7));
  assert.deepEqual(await h.message(), [0, 0, 1, 0, 8]);
  command('position', 0, 3, 'cell');
  h.result(await next('"changed"', 'javascript', { line: 0, character: 3 }), token(2, 0, 0, 9));
  assert.deepEqual(await h.message(), [2, 0, 0, 0, 9]);
  await h.stop();
});

test('a syntax theme change is observable even between two themes of the same kind', async t => {
  const { h, command } = await setup(t, { text: null });
  const changes = () => { command('theme'); return h.message(); };
  assert.equal(await changes(), 0);
  const theme = { type: 'colorTheme', id: 'Another Dark', kind: 'dark' };
  h.send(theme);
  assert.equal(await changes(), 1);
  h.send(theme);
  assert.equal(await changes(), 1);
  h.send({ ...theme, syntaxRevision: 'initial' });
  assert.equal(await changes(), 1);
  h.send({ ...theme, syntaxRevision: 'new palette' });
  assert.equal(await changes(), 2);
  h.send({ ...theme, syntaxRevision: 'new palette' });
  assert.equal(await changes(), 2);
  h.send({ ...theme, id: 'Default Light Modern', kind: 'light' });
  assert.equal(await changes(), 3);
  await h.stop();
});

test('token and full highlighting APIs enforce the pinned proposal gates', async t => {
  const { h, command } = await setup(t, { denied: true });
  command('gates');
  assert.deepEqual(await h.message(), [true, true, true]);
  assert.ok(!h.pendingTypes().includes('syntaxTokens'));
  await h.stop();
});
