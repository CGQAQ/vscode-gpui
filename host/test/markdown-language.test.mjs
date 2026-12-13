import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, symlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

const pos = (line, character) => ({ line, character });

async function editor(t, settings = {}, alias = false) {
  const p = project(t);
  if (alias) {
    const link = join(p.dir, 'workspace-alias');
    symlinkSync(p.root, link, 'junction');
    p.root = link;
  }
  p.env = { CODE_GPUI_BUILTIN_MARKDOWN: '1' };
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  const h = await launch(t, p);
  assert.deepEqual(h.ready.extensions, []);
  let version = 0, session = 0;
  function edit(name, text, position = pos(0, 0), active = true) {
    const doc = {
      type: 'document', path: join(p.root, name), version: ++version, languageId: 'plaintext',
      text, dirty: true, active, anchor: position, activePosition: position,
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
  return { h, edit, send, ask, root: p.root, dir: p.dir };
}

test('Markdown outline, folding and selection ranges follow headings, ignoring fenced examples', async t => {
  const { h, edit, ask } = await editor(t);
  const text = '# Hello\r\n\r\n## Notes 😀\r\n\r\nBody\r\n\r\n~~~md\r\n# Example\r\n~~~\r\n';
  const doc = edit('draft.markdown', text, pos(4, 1));
  assert.equal((await h.next('mode')).languageId, 'markdown');
  const items = await ask('documentSymbols', doc);
  assert.deepEqual(items.map(i => i.name), ['# Hello', '## Notes 😀']);
  assert.equal(items[1].container, '# Hello');
  assert.deepEqual(items[1].end, pos(2, 11));
  assert.ok((await ask('foldingRanges', doc)).some(f => f.start === 0 && f.end > 3));
  assert.ok((await ask('selectionRanges', doc)).some(r => r.start.line === 4));
  await h.stop();
});

test('local heading completion replaces a partial slug, preserving Unicode and CRLF text', async t => {
  const { h, edit, ask } = await editor(t);
  const text = '# Installation Guide\r\n\r\n🌏 [See](#ins)';
  const doc = edit('readme.md', text, pos(2, 13));
  const items = await ask('complete', doc);
  assert.equal(items[0].label, '#installation-guide');
  h.send({ type: 'acceptCompletion', session: 1, index: 0 });
  const result = await h.next('completionEdit');
  assert.equal(result.text, text.replace('#ins', '#installation-guide'));
  h.result(result);
  await h.stop();
});

test('workspace symbols, links, definitions and references use an unsaved sibling in preference to disk', async t => {
  const { h, edit, ask, root } = await editor(t);
  writeFileSync(join(root, 'page.md'), '# Saved heading\n');
  writeFileSync(join(root, 'closed.md'), '# Closed heading\n\n[Read](page.md#new-heading)');
  const target = edit('page.md', '# Title\n\n## New heading\n', pos(2, 5), false);
  const doc = edit('intro.md', '[Read](page.md#new-heading)', pos(0, 18));
  await h.next('refreshDocumentLinks');
  assert.deepEqual((await ask('documentLinks', doc)).map(l => l.start), [pos(0, 7)]);
  const [def] = (await ask('language', doc, { feature: 'definition' })).links;
  assert.equal(def.targetUri, fileUri(target.path));
  assert.equal(def.targetRange.start.line, 2);
  const refs = (await ask('language', doc, { feature: 'references' })).links;
  assert.ok(refs.some(r => r.targetUri === fileUri(join(root, 'closed.md'))));
  const symbols = await ask('workspaceSymbols', doc, { query: 'heading' });
  assert.deepEqual(symbols.map(i => i.name).sort(), ['# Closed heading', '## New heading']);
  await h.stop();
});

test('renaming a heading updates links across saved and modified files in a single WorkspaceEdit', async t => {
  const { h, edit, send, root } = await editor(t);
  const path = join(root, 'readme.md');
  const original = '[Read](page.md#the-title)\r\n';
  writeFileSync(path, original);
  const doc = edit('page.md', '# The Title\n\n[Here](#the-title)', pos(0, 5));
  send('language', doc, { feature: 'renameSymbol' });
  const pick = await h.next('pick');
  assert.equal(pick.initialValue, 'The Title');
  h.result(pick, 'Next Steps');
  const transaction = await h.next('workspaceEdit');
  const changes = new Map(transaction.changes.map(c => [c.path, c]));
  assert.equal(changes.get(doc.path).version, doc.version);
  assert.equal(changes.get(doc.path).text, '# Next Steps\n\n[Here](#next-steps)');
  assert.equal(changes.get(path).original, original);
  assert.equal(changes.get(path).text, '[Read](page.md#next-steps)\r\n');
  assert.equal(readFileSync(path, 'utf8'), original);
  h.result(transaction);
  await h.stop();
});

test('link diagnostics honor settings and clear after unsaved edits', async t => {
  const { h, edit } = await editor(t, { 'markdown.validate.enabled': true, 'markdown.validate.fileLinks.enabled': 'ignore' });
  edit('page.md', '# Header\n\n[Oops](#missing)\n\n[Unknown](missing.md)');
  const issues = (await h.next('diagnostics')).items;
  assert.equal(issues.length, 1);
  assert.equal(issues[0].line, 2);
  assert.equal(issues[0].source, 'markdown');
  edit('page.md', '# Header\n\n[Fixed](#header)');
  assert.deepEqual((await h.next('diagnostics')).items, []);
  await h.stop();
});

test('links cannot open command URIs or files outside workspace roots', async t => {
  const { h, edit, ask, root, dir } = await editor(t);
  writeFileSync(join(dir, 'outside.md'), '# Private');
  if (process.platform !== 'win32') symlinkSync(join(dir, 'outside.md'), join(root, 'alias.md'));
  const text = '[Parent](../outside.md#private)\n[Command](command:run)\n[Alias](alias.md)\n[Local](#here)\n\n# Here';
  const doc = edit('intro.md', text, pos(0, 25));
  await h.next('refreshDocumentLinks');
  assert.deepEqual((await ask('documentLinks', doc)).map(l => l.start.line), [3]);
  assert.deepEqual((await ask('language', doc, { feature: 'definition' })).links, []);
  await h.stop();
});

test('path and header suggestions can be turned off per workspace', async t => {
  const { h, edit, ask } = await editor(t, { 'markdown.suggest.paths.enabled': false });
  const doc = edit('note.md', '# Heading\n\n[See](#', pos(2, 7));
  assert.deepEqual(await ask('complete', doc), []);
  await h.stop();
});

test('folder completion and linked heading suggestions use in-memory target headings', async t => {
  const { h, edit, ask, root } = await editor(t);
  writeFileSync(join(root,'notes.md'), '# Saved');
  const doc = edit('notes.md', '[home](', pos(0, 7));
  assert.ok((await ask('complete', doc)).some(item => item.label === 'notes.md'));
  edit('notes.md', '# New target', pos(0, 0), false);
  const next = edit('guide.md', '[see](notes.md#', pos(0, 15));
  const items = await ask('complete', next);
  assert.deepEqual(items.map(i => i.label), ['#new-target']);
  await h.stop();
});

test('workspace aliases keep paths consistent while canonical boundaries still apply to links', async t => {
  const { h, edit, ask, root, dir } = await editor(t, {}, true);
  const page = join(root, 'page.md');
  writeFileSync(page, '# Topic');
  const outside = join(dir, 'outside');
  mkdirSync(outside);
  writeFileSync(join(outside, 'file.md'), '# Outside');
  symlinkSync(outside, join(root, 'escape'), 'junction');
  const doc = edit('notes.md', '[home](', pos(0, 7));
  assert.ok((await ask('complete', doc)).some(item => item.label === 'page.md'));
  const next = edit('notes.md', '[local](page.md) [outside](escape/file.md)');
  await h.next('refreshDocumentLinks');
  assert.equal((await ask('documentLinks', next)).length, 1);
  const symbols = await ask('workspaceSymbols', next, { query: 'Topic' });
  assert.deepEqual(symbols.map(s => s.path), [page]);
  await h.stop();
});

test('Markdown quick fix removes an unused final definition without editing earlier lines', async t => {
  const { h, edit, send } = await editor(t, { 'markdown.validate.enabled': true });
  const doc = edit('draft.md', '🌏\r\n\r\n[unused]: #nowhere', pos(2, 4));
  await h.next('diagnostics');
  send('language', doc, { feature: 'codeAction' });
  const prompt = await h.next('pick');
  const fix = prompt.items.find(i => i.label.includes('Remove unused'));
  assert.ok(fix);
  h.result(prompt, fix.handle);
  const change = await h.next('edit');
  assert.equal(change.text, '🌏\r\n\r\n');
  h.result(change);
  await h.stop();
});

test('cross-file Markdown rename uses the closed file encoding to compute exact link offsets', async t => {
  const { h, edit, send, root } = await editor(t, { '[markdown]': { 'files.encoding': 'windows1252' } });
  const path = join(root, 'legacy.md');
  const original = '€ Ã© [Here](page.md#hello)\r\n';
  const bytes = Buffer.concat([Buffer.from([0x80, 32, 0xc3, 0xa9]), Buffer.from(' [Here](page.md#hello)\r\n')]);
  writeFileSync(path, bytes);
  const doc = edit('page.md', '# Hello', pos(0, 5));
  send('language', doc, { feature: 'renameSymbol' });
  const pick = await h.next('pick');
  h.result(pick, 'New Guide');
  const transaction = await h.next('workspaceEdit');
  const legacy = transaction.changes.find(item => item.path === path);
  assert.deepEqual(legacy, { path, original, encoding: 'windows1252', text: original.replace('#hello', '#new-guide') });
  h.result(transaction);
  assert.deepEqual(readFileSync(path), bytes);
  await h.stop();
});
