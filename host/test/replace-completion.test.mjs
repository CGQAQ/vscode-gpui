import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const pos = (character, line = 0) => ({ line, character });

async function setup(t, text = 'consolee', position = pos(3), settings) {
  const p = project(t);
  if (settings) {
    mkdirSync(resolve(p.root, '.vscode'));
    writeFileSync(resolve(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  }
  const h = await launch(t, p, resolve('test/replace-fixture'));
  const doc = { type: 'document', path: resolve(p.root, 'replace.js'), version: 1, text, languageId: 'javascript',
    explicitLanguage: true, active: true, dirty: false, anchor: position, activePosition: position };
  h.send(doc);
  const complete = async (session, automatic = false) => {
    h.send({ type: 'complete', path: doc.path, session, version: doc.version, anchor: position,
      position, automatic, triggerCharacter: automatic ? 'n' : undefined });
    const result = await h.next('completions');
    assert.equal(result.session, session);
    return result;
  };
  const accept = (session, index, alternative) => h.send({ type: 'acceptCompletion', session, index, alternative });
  const edit = async (session, index, alternative) => {
    accept(session, index, alternative);
    const result = await h.next('completionEdit');
    assert.equal(result.session, session);
    return result;
  };
  return { h, doc, complete, accept, edit };
}

test('default word ranges retain their suffix unless alternative acceptance requests replacement', async t => {
  const { h, complete, edit } = await setup(t);
  for (const [session, automatic] of [[1, false], [2, true]]) {
    const { preferred, items } = await complete(session, automatic);
    assert.deepEqual(items.map(i => i.label), ['contact', 'console']);
    assert.equal(preferred, 1);
    const result = await edit(session, preferred, automatic ? true : undefined);
    assert.equal(result.text, automatic ? 'console' : 'consolesolee');
    assert.deepEqual(result.position, pos(7));
    h.result(result, undefined, false);
  }
  await h.stop();
});

test('language-specific replace mode can be inverted for an individual suggestion', async t => {
  const { h, complete, edit } = await setup(t, 'consolee', pos(3), {
    'editor.suggest.insertMode': 'insert', '[javascript]': { 'editor.suggest.insertMode': 'replace' },
  });
  for (const [session, alternative] of [[1, false], [2, true]]) {
    await complete(session);
    const result = await edit(session, 0, alternative);
    assert.equal(result.text, alternative ? 'contactsolee' : 'contact');
    assert.deepEqual(result.position, pos(7));
    h.result(result, undefined, false);
  }
  await h.stop();
});

test('a single explicit range keeps its original behavior in both acceptance modes', async t => {
  const { h, complete, edit } = await setup(t, 'single');
  for (const session of [1, 2]) {
    await complete(session);
    const result = await edit(session, 0, session === 2);
    assert.equal(result.text, 'singular');
    h.result(result, undefined, false);
  }
  await h.stop();
});

test('explicit paired ranges preserve resolved imports, UTF-16 snippet stops, CRLF and command arguments', async t => {
  const { h, doc, complete, edit } = await setup(t, 'head\r\n🐈 con-old;\r\ntail', pos(6, 1));
  await complete(1, true);
  const result = await edit(1, 0, true);
  const expected = 'import x;\r\nhead\r\n🐈 console.log(value);\r\ntail';
  assert.equal(result.text, expected);
  const start = expected.replaceAll('\r\n', '\n').indexOf('value');
  assert.deepEqual(result.tabstops, [
    { index: 1, start, end: start + 5 }, { index: 0, start: start + 6, end: start + 6 },
  ]);
  assert.deepEqual(result.position, pos('🐈 console.log(value)'.length, 2));
  h.send({ ...doc, text: expected, version: 2, dirty: true, anchor: result.position, activePosition: result.position });
  h.result(result);
  assert.deepEqual(await h.message(), { typed: true, text: expected });
  await h.stop();
});

test('preselection never promotes a weak match above an exact match', async t => {
  const { h, complete } = await setup(t, 'conrank');
  const result = await complete(1, true);
  assert.deepEqual(result.items.map(i => i.label), ['con', 'console']);
  assert.equal(result.preferred ?? 0, 0);
  await h.stop();
});

test('mismatched paired ranges cannot replace unrelated text', async t => {
  const { h, complete } = await setup(t, 'conbad');
  assert.deepEqual((await complete(1)).items, []);
  await h.stop();
});

test('alternative acceptance ignores obsolete native sessions', async t => {
  const { h, complete, accept, edit } = await setup(t);
  await complete(1);
  await complete(2);
  accept(1, 1, true);
  const result = await edit(2, 1, false);
  assert.equal(result.text, 'consolesolee');
  h.result(result, undefined, false);
  await h.stop();
});
