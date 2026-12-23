import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const sample = 'const size = scale(42);\n';
const pos = (line, character) => ({ line, character });
const type = { position: pos(0, 10), label: ': number', kind: 1 };
const parameter = { position: pos(0, 19), label: 'value:', kind: 2, paddingRight: true };

async function setup(t, text = sample, settings) {
  const p = project(t);
  if (settings) {
    mkdirSync(resolve(p.root, '.vscode'));
    writeFileSync(resolve(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  }
  const h = await launch(t, p, resolve('test/inlay-fixture'));
  const doc = { type: 'document', path: resolve(p.root, 'inlays.js'), version: 1, text,
    active: true, dirty: true, languageId: 'javascript', explicitLanguage: true };
  h.send(doc);
  await h.next('refreshInlayHints');
  const request = (session, file = doc, start = pos(0, 0), end = pos(1, 0)) =>
    h.send({ type: 'inlayHints', session, path: file.path, version: file.version, start, end });
  const result = async (session, file = doc) => {
    const reply = await h.next('inlayHints');
    assert.equal(reply.session, session);
    assert.equal(reply.version, file.version);
    assert.equal(reply.path, file.path);
    return reply.items;
  };
  const wait = async session => {
    h.command('test.pauseInlays');
    assert.equal(await h.message(), 'armed');
    request(session);
    assert.equal(await h.message(), 'waiting');
  };
  return { h, doc, request, result, wait };
}

test('native inlay hints flatten label parts, retain padding and respect UTF-16 ranges', async t => {
  const { h, doc, request, result } = await setup(t);
  request(1);
  assert.deepEqual(await result(1), [type, parameter]);
  request(2, doc, pos(0, 11), pos(0, 19));
  assert.deepEqual(await result(2), [parameter]);
  const updated = { ...doc, version: 2, text: '🐈\r\n' + sample };
  h.send(updated);
  request(3, updated, pos(0, 0), pos(2, 0));
  assert.deepEqual(await result(3, updated), [{ position: pos(0, 2), label: 'label with controls' }]);
  request(4, updated, pos(0, 1), pos(2, 0));
  assert.deepEqual(await result(4, updated), []);
  await h.stop();
});

test('public inlay API preserves typed labels, locations, commands, Markdown and edits', async t => {
  const { h, doc, wait } = await setup(t);
  await wait(1);
  h.command('test.inlayApi');
  assert.deepEqual(await h.message(), {
    count: 2, typed: true, label: 'number', kind: 1, at: 10, file: doc.path,
    command: 'test.changeInlays', args: [42], tooltip: '**inferred**', edit: ': number', parameter: 'value:',
  });
  h.send({ type: 'dismissInlayHints', session: 1 });
  assert.equal(await h.message(), 'cancelled');
  await h.stop();
});

test('inlay provider events and disposal refresh the native editor', async t => {
  const { h, request, result } = await setup(t);
  h.command('test.changeInlays');
  await h.next('refreshInlayHints');
  request(1);
  assert.deepEqual(await result(1), [{ ...type, label: ': float' }, { ...parameter, label: 'input:' }]);
  h.command('test.removeInlays');
  await h.next('refreshInlayHints');
  request(2);
  assert.deepEqual(await result(2), []);
  await h.stop();
});

test('inlay requests are independent across editors and cancel on replacement, edit or close', async t => {
  const { h, doc, request, result, wait } = await setup(t);
  await wait(1);
  const other = { ...doc, path: resolve(doc.path, '..', 'other', 'inlays.js'), active: false };
  h.send(other);
  request(2, other);
  assert.deepEqual(await result(2, other), [type, parameter]);
  request(3);
  assert.equal(await h.message(), 'cancelled');
  assert.deepEqual(await result(3), [type, parameter]);
  await wait(4);
  h.send({ type: 'dismissInlayHints', session: 1 });
  h.send(Object.assign(doc, { version: 2, text: sample + '\n' }));
  assert.equal(await h.message(), 'cancelled');
  await wait(5);
  h.send({ type: 'close', path: doc.path });
  assert.equal(await h.message(), 'cancelled');
  request(6, other);
  assert.deepEqual(await result(6, other), [type, parameter]);
  await h.stop();
});

test('language-specific inlay settings can hide labels without disabling extension queries', async t => {
  const { h, request, result } = await setup(t, sample, {
    'editor.inlayHints.enabled': 'on',
    '[javascript]': { 'editor.inlayHints.enabled': 'off' },
  });
  request(1);
  assert.deepEqual(await result(1), []);
  h.command('test.inlayApi');
  assert.equal((await h.message()).count, 2);
  await h.stop();
});

test('hints of a line stop at the longest length, and can have room around them', async t => {
  const long = await setup(t, 'many');
  long.request(1, long.doc, pos(0, 0), pos(0, 4));
  assert.deepEqual((await long.result(1)).map(item => item.label), ['x'.repeat(43) + '…']);
  await long.h.stop();
  const short = await setup(t, sample, { 'editor.inlayHints.maximumLength': 10 });
  short.request(1);
  assert.deepEqual((await short.result(1)).map(item => item.label), [': number', 'va…']);
  await short.h.stop();
  const padded = await setup(t, sample, { '[javascript]': { 'editor.inlayHints.padding': true } });
  padded.request(1);
  assert.deepEqual((await padded.result(1)).map(item => item.label), ['\u200a: number\u200a', '\u200avalue:\u200a']);
  await padded.h.stop();
});

test('native inlay hints bound the list and individual label length', async t => {
  const { h, doc, request, result } = await setup(t, 'many', { 'editor.inlayHints.maximumLength': 0 });
  request(1, doc, pos(0, 0), pos(0, 4));
  const items = await result(1);
  assert.equal(items.length, 2000);
  assert.equal(items[0].label.length, 256);
  await h.stop();
});
