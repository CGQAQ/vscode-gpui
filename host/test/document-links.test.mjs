import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const pos = (character, line = 0) => ({ line, character });
const span = (start, end) => ({ start: pos(start), end: pos(end) });
const sample = '😀 [[target.txt]] https://replace.invalid blocked https://plain.test.';
async function setup(t, disabled = false) {
  const p = project(t);
  if (disabled) {
    mkdirSync(resolve(p.root, '.vscode'));
    writeFileSync(resolve(p.root, '.vscode/settings.json'), '{"[plaintext]":{"editor.links":false}}');
  }
  const target = resolve(p.root, 'target.txt');
  writeFileSync(target, 'file\n12345\n');
  const h = await launch(t, p, resolve('test/links-fixture'));
  const doc = { type: 'document', path: resolve(p.root, 'links.txt'), version: 1, active: true, dirty: true,
    text: sample, languageId: 'plaintext', explicitLanguage: true };
  h.send(doc);
  await h.next('refreshDocumentLinks');
  const links = async session => {
    h.send({ type: 'documentLinks', path: doc.path, session, version: doc.version });
    const reply = await h.next('documentLinks');
    assert.equal(reply.session, session);
    return reply.items;
  };
  const run = (session, index, beside) => h.send({ type: 'runDocumentLink', session, index, path: doc.path, beside });
  const api = async count => {
    h.send({ type: 'command', id: 'test.linksApi', args: [count] });
    return h.message();
  };
  return { h, target, doc, links, run, api };
}

test('document links merge extension and automatic ranges, preserve lazy objects and honor file selections', async t => {
  const { h, target, doc, links, run, api } = await setup(t);
  assert.deepEqual(await links(1), [span(5, 15), span(18, 41), span(42, 49), span(50, 68)]);
  const all = [[true, 5, null, 'Open reference'], [true, 18, 'https', null], [true, 42, 'command', null], [true, 50, 'https', null]];
  assert.deepEqual(await api(0), all);
  all[0][2] = 'file';
  assert.deepEqual(await api(1), all);
  h.send({ type: 'language', feature: 'hover', id: 7, path: doc.path, version: 1, position: pos(7) });
  assert.match((await h.next('lookup')).markdown, /Open reference.*click/);
  h.command('test.openLink');
  await h.next('openDocumentLink');
  run(1, 0, true);
  const open = await h.next('open');
  assert.equal(open.path, target);
  assert.equal(open.column, -2);
  h.send({ ...doc, path: target, text: 'file\n12345\n', dirty: false });
  h.result(open);
  assert.deepEqual(await h.next('selection'), { type: 'selection', path: target, anchor: pos(1, 1), activePosition: pos(4, 1) });
  await h.stop();
});

test('vscode.open goes to the place that its link names', async t => {
  const { h, target, doc } = await setup(t);
  // A place after the end is the end.
  for (const [place, anchor, activePosition] of [
    ['L2,3', pos(2, 1), pos(2, 1)], ['1,2-L2,9', pos(1), pos(5, 1)], ['L70', pos(0, 2), pos(0, 2)],
  ]) {
    h.send({ ...doc, version: ++doc.version });
    h.send({ type: 'command', id: 'test.openPlace', args: [place] });
    const open = await h.next('open');
    assert.equal(open.path, target);
    h.send({ ...doc, path: target, text: 'file\n12345\n', dirty: false });
    h.result(open);
    assert.deepEqual(await h.next('selection'), { type: 'selection', path: target, anchor, activePosition });
    assert.deepEqual(await h.message(), [anchor.line, anchor.character, activePosition.line, activePosition.character]);
  }
  await h.stop();
});

test('only current sessions can request HTTPS approval and command targets never execute', async t => {
  const { h, doc, links, run } = await setup(t);
  await links(1);
  h.send({ type: 'dismissDocumentLinks', path: doc.path, session: 1 });
  run(1, 3);
  await links(2);
  run(2, 2);
  assert.equal((await h.next('message')).text, 'Unsupported document link.');
  run(2, 1);
  const replaced = await h.next('openExternal');
  assert.equal(replaced.url, 'https://example.org/');
  h.result(replaced, false, false);
  run(2, 3);
  const plain = await h.next('openExternal');
  assert.equal(plain.url, 'https://plain.test/');
  h.result(plain, false, false);
  await h.stop();
});

test('in-flight document link resolution is cancelled on editor changes', async t => {
  const { h, doc, links, run } = await setup(t);
  await links(1);
  h.command('test.pauseLinks');
  assert.equal(await h.message(), 'armed');
  run(1, 0);
  assert.equal(await h.message(), 'waiting');
  h.send({ ...doc, text: 'new text', version: 2 });
  assert.equal(await h.message(), 'cancelled');
  await h.stop();
});

test('editor.links disables native links without removing the public command', async t => {
  const { h, links, api } = await setup(t, true);
  assert.deepEqual(await links(9), []);
  assert.deepEqual((await api(1))[0], [true, 5, 'file', 'Open reference']);
  h.command('test.removeLinks');
  await h.next('refreshDocumentLinks');
  assert.equal((await api(1)).length, 2);
  await h.stop();
});
