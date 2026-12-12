import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const sample = 'const palette = ["#ff6633", "#33bbff"];\n';
const range = (line, start, end) => ({ start: { line, character: start }, end: { line, character: end } });
const orange = { range: range(0, 18, 25), color: { red: 1, green: 0.4, blue: 0.2, alpha: 1 } };
const blue = { range: range(0, 29, 36), color: { red: 0.2, green: 187 / 255, blue: 1, alpha: 1 } };

async function setup(t, settings) {
  const p = project(t);
  if (settings) {
    mkdirSync(resolve(p.root, '.vscode'));
    writeFileSync(resolve(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  }
  const h = await launch(t, p, resolve('test/color-fixture'));
  const doc = { type: 'document', path: resolve(p.root, 'colors.js'), version: 1, text: sample,
    active: true, dirty: true, languageId: 'javascript', explicitLanguage: true };
  h.send(doc);
  assert.equal((await h.next('refreshDocumentColors')).enabled, true);
  const request = (session, file = doc) =>
    h.send({ type: 'documentColors', session, path: file.path, version: file.version });
  const result = async (session, file = doc) => {
    const reply = await h.next('documentColors');
    assert.equal(reply.session, session);
    assert.equal(reply.version, file.version);
    assert.equal(reply.path, file.path);
    return reply.items;
  };
  const wait = async session => {
    h.command('test.pauseColors');
    assert.equal(await h.message(), 'armed');
    request(session);
    assert.equal(await h.message(), 'waiting');
  };
  return { h, doc, request, result, wait };
}

test('native colors sort and deduplicate valid UTF-16 ranges and preserve alpha', async t => {
  const { h, doc, request, result } = await setup(t);
  request(1);
  assert.deepEqual(await result(1), [orange, blue]);
  const updated = { ...doc, version: 2, text: '🐈#ff6633\r\n#33bbff80' };
  h.send(updated);
  request(2, updated);
  assert.deepEqual(await result(2, updated), [
    { ...orange, range: range(0, 2, 9) },
    { range: range(1, 0, 9), color: { ...blue.color, alpha: 128 / 255 } },
  ]);
  request(3);
  assert.deepEqual(await result(3), []);
  await h.stop();
});

test('public color queries in a background file preserve typed presentations, edits and focus', async t => {
  const { h, doc, wait } = await setup(t);
  await wait(1);
  const path = resolve(doc.path, '../other/colors.js');
  h.send({ type: 'command', id: 'test.colorApi', args: [path] });
  const open = await h.next('open');
  assert.equal(open.path, path);
  assert.equal(open.background, true);
  h.send({ ...doc, path, active: false, text: '/*🐈*/' + sample });
  h.result(open);
  assert.deepEqual(await h.message(), {
    count: 2, typed: true, labels: ['rgba(1,0.4,0.2,1)', 'orange'],
    replacement: 'rgba(1,0.4,0.2,1)', start: 24, extra: '// palette\n', active: doc.path,
  });
  h.send({ type: 'dismissDocumentColors', session: 1 });
  assert.equal(await h.message(), 'cancelled');
  await h.stop();
});

test('colors in split editors cancel independently on replacement, change or close', async t => {
  const { h, doc, request, result, wait } = await setup(t);
  await wait(1);
  const other = { ...doc, path: resolve(doc.path, '../other/colors.js'), active: false };
  h.send(other);
  request(2, other);
  assert.deepEqual(await result(2, other), [orange, blue]);
  request(3);
  assert.equal(await h.message(), 'cancelled');
  assert.deepEqual(await result(3), [orange, blue]);
  await wait(4);
  h.send(Object.assign(doc, { version: 2, text: sample + '\n' }));
  assert.equal(await h.message(), 'cancelled');
  await wait(5);
  h.send({ type: 'close', path: doc.path });
  assert.equal(await h.message(), 'cancelled');
  request(6, other);
  assert.deepEqual(await result(6, other), [orange, blue]);
  await h.stop();
});

test('disposing a color provider cancels outstanding requests and clears swatches', async t => {
  const { h, request, result, wait } = await setup(t);
  await wait(1);
  h.command('test.removeColors');
  assert.equal((await h.next('refreshDocumentColors')).enabled, false);
  assert.equal(await h.message(), 'cancelled');
  request(2);
  assert.deepEqual(await result(2), []);
  h.command('test.colorApi');
  assert.deepEqual(await h.message(), { count: 0 });
  await h.stop();
});

test('language-specific color settings hide swatches without disabling extension APIs', async t => {
  const { h, request, result } = await setup(t, {
    'editor.colorDecorators': true, '[javascript]': { 'editor.colorDecorators': false },
  });
  request(1);
  assert.deepEqual(await result(1), []);
  h.command('test.colorApi');
  assert.equal((await h.message()).count, 2);
  await h.stop();
});

test('the color decorator limit applies in document order and only to native swatches', async t => {
  const { h, request, result } = await setup(t, { 'editor.colorDecoratorsLimit': 1 });
  request(1);
  assert.deepEqual(await result(1), [orange]);
  h.command('test.colorApi');
  assert.equal((await h.message()).count, 2);
  await h.stop();
});
