import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function fixture(t) {
  const p = project(t);
  const target = resolve(p.root, 'target #1.txt');
  writeFileSync(target, '\uFEFF😀 abc\r\n');
  const h = await launch(t, p, resolve('test/language-fixture'));
  const document = {
    type: 'document', languageId: 'plaintext', path: p.path, version: 4, text: 'abc\n',
    active: true, dirty: true, activePosition: { line: 0, character: 1 },
  };
  h.send(document);
  const ask = (feature, opts) => h.send({
    type: 'language', feature, path: p.path, version: 4, position: { line: 0, character: 1 }, ...opts,
  });
  return { h, ask, document, target };
}

test('aggregates matching hover providers and returns unique UTF-16 locations', async t => {
  const { h, ask } = await fixture(t);
  ask('hover', { id: 7 });
  const hover = await h.next('lookup');
  assert.equal(hover.id, 7);
  assert.equal(hover.markdown, '**abc** at 1\n\n---\n\nAnother provider');
  for (const [feature, count] of Object.entries({ definition: 2, references: 2, declaration: 1, implementation: 1, typeDefinition: 1 })) {
    ask(feature);
    const result = await h.next('lookup');
    assert.equal(result.feature, feature);
    assert.equal(result.links.length, count);
    const link = result.links.find(link => link.targetUri.endsWith('target%20%231.txt'));
    assert.deepEqual(link.targetSelectionRange, { start: { line: 0, character: 3 }, end: { line: 0, character: 6 } });
  }
  ask('definition', { id: 8, version: 3 });
  assert.equal((await h.next('lookup')).links, undefined);
  h.command('symbols.api');
  assert.deepEqual(await h.message(), [3, true, true, 'hello']);
  await h.stop();
});

test('rename preselects the symbol, stages a single atomic edit, never writes files', async t => {
  const { h, ask, document, target } = await fixture(t);
  ask('renameSymbol', { position: { line: 0, character: 4 } });
  assert.equal((await h.next('message')).text, 'Select the symbol.');
  ask('renameSymbol');
  const prompt = await h.next('pick');
  assert.equal(prompt.initialValue, 'abc');
  h.result(prompt, 'renamed');
  const edit = await h.next('workspaceEdit');
  assert.deepEqual(edit.changes, [
    { path: document.path, version: 4, text: 'renamed\n',
      spans: [{ start: 0, end: 0, length: 3 }, { start: 1, end: 3, length: 3 }] },
    { path: target, original: '\uFEFF😀 abc\r\n', text: '😀 renamed\r\n' },
  ]);
  assert.equal(edit.title, 'Renaming abc to renamed');
  h.result(edit, null);
  assert.equal(readFileSync(target, 'utf8'), '\uFEFF😀 abc\r\n');
  h.send({ ...document, path: target, text: '😀 abc\r\n', active: false, version: 9 });
  h.command('symbols.bulk');
  const bulk = await h.next('workspaceEdit');
  assert.equal(bulk.changes[1].version, 9);
  assert.equal(bulk.title, undefined);
  h.result(bulk, null, false);
  assert.equal(await h.message(), false);
  // An edit that also deletes a file is nothing without the first half.
  h.command('symbols.invalid');
  h.result(await h.next('workspaceEdit'), null, false);
  assert.equal(await h.message(), false);
  await h.stop();
});

test('resolves actions lazily and executes the associated command after edits', async t => {
  const { h, ask, document } = await fixture(t);
  ask('codeAction', { anchor: { line: 0, character: 3 } });
  const prompt = await h.next('codeActionList');
  assert.equal(prompt.items[0].label, 'Replace abc');
  h.result(prompt, { index: 0 });
  const edit = await h.next('edit');
  assert.equal(edit.text, 'fix\n');
  h.send({ ...document, version: 5, text: edit.text });
  h.result(edit, null);
  assert.deepEqual(await h.message(), [1, 3]);
  await h.stop();
});
