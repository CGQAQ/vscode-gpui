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
  assert.equal((await h.next('refreshDocumentColors')).enabled, true);
  h.send(doc);
  // The extension starts with the first file of its language.
  assert.equal((await h.next('refreshDocumentColors')).enabled, true);
  const request = (session, file = doc) =>
    h.send({ type: 'documentColors', session, path: file.path, version: file.version });
  const result = async (session, file = doc, from = 'extension') => {
    const reply = await h.next('documentColors');
    assert.equal(reply.session, session);
    assert.equal(reply.version, file.version);
    assert.equal(reply.path, file.path);
    return reply.items.map(({ provider, ...item }) => {
      assert.equal(provider >= 0, from === 'extension');
      return item;
    });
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
  mkdirSync(resolve(path, '..'));
  writeFileSync(path, '/*🐈*/' + sample);
  h.send({ type: 'command', id: 'test.colorApi', args: [path] });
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

test('two editors of a file ask for its colors at the same time', async t => {
  const { h, doc, request, result, wait } = await setup(t);
  await wait(1);
  h.send({ type: 'documentColors', session: 2, path: doc.path, version: 1, view: 7 });
  assert.deepEqual(await result(2), [orange, blue]);
  // The first one still waits. Its next question ends the one before.
  request(3);
  assert.equal(await h.message(), 'cancelled');
  assert.deepEqual(await result(3), [orange, blue]);
  await h.stop();
});

test('disposing a color provider cancels outstanding requests and leaves the colors of every language', async t => {
  const { h, doc, request, result, wait } = await setup(t);
  await wait(1);
  h.command('test.removeColors');
  assert.equal((await h.next('refreshDocumentColors')).enabled, true);
  assert.equal(await h.message(), 'cancelled');
  request(2);
  assert.deepEqual(await result(2, doc, 'default'), [orange, blue]);
  h.command('test.colorApi');
  const { count, typed, labels, replacement } = await h.message();
  assert.deepEqual({ count, typed, labels, replacement }, { count: 2, typed: true,
    labels: ['rgb(255, 102, 51)', 'hsl(15, 100%, 60%)', '#ff6633'], replacement: 'rgb(255, 102, 51)' });
  await h.stop();
});

const plain = {
  text: 'red #f00 rgb(0, 0, 255)\r\n"#00ff0080" hsla(120, 100%, 25%, 0.5) id#fff\n#abc #12',
  items: [
    { range: range(0, 4, 8), color: { red: 1, green: 0, blue: 0, alpha: 1 } },
    { range: range(0, 9, 23), color: { red: 0, green: 0, blue: 1, alpha: 1 } },
    { range: range(1, 1, 10), color: { red: 0, green: 1, blue: 0, alpha: 0.502 } },
    { range: range(1, 12, 37), color: { red: 0, green: 128 / 255, blue: 0, alpha: 0.5 } },
    { range: range(2, 0, 4), color: { red: 170 / 255, green: 187 / 255, blue: 204 / 255, alpha: 1 } },
  ],
};

test('CSS colors are found in a language without a provider', async t => {
  const { h, doc, request, result } = await setup(t);
  const notes = { ...doc, path: resolve(doc.path, '../notes.txt'), languageId: 'plaintext', text: plain.text };
  h.send(notes);
  request(1, notes);
  assert.deepEqual(await result(1, notes, 'default'), plain.items);
  await h.stop();
});

test('default colors come with those of an extension only when they are always wanted, or never', async t => {
  const { h, doc, request } = await setup(t, {
    'editor.defaultColorDecorators': 'always', '[plaintext]': { 'editor.defaultColorDecorators': 'never' },
  });
  const both = Object.assign(doc, { version: 2, text: '#ff6633 #abcdef' });
  h.send(both);
  request(1);
  const { items } = await h.next('documentColors');
  // A color that both know is shown once, and the extension writes it.
  assert.deepEqual(items.map(item => [item.range.start.character, item.provider >= 0]), [[0, true], [8, false]]);
  const notes = { ...doc, path: resolve(doc.path, '../notes.txt'), languageId: 'plaintext', text: plain.text };
  h.send(notes);
  request(2, notes);
  assert.deepEqual((await h.next('documentColors')).items, []);
  await h.stop();
});

test('an old name of the setting turns the swatches of one language off', async t => {
  const { h, request, result } = await setup(t, { 'javascript.colorDecorators.enable': false });
  request(1);
  assert.deepEqual(await result(1), []);
  await h.stop();
});

test('a picked color is written as its provider wants', async t => {
  const { h, doc, request } = await setup(t);
  request(1);
  const [{ range: place, provider }] = (await h.next('documentColors')).items;
  const ask = (id, event) => h.send({ type: 'colorPresentations', id, path: doc.path, version: doc.version,
    range: place, color: [1, 0, 0, 1], provider, ...event });
  ask(1);
  const label = 'rgba(1,0,0,1)';
  assert.deepEqual((await h.next('colorPresentations')), { type: 'colorPresentations', id: 1, items: [
    { label, edit: { range: place, text: label }, more: [{ range: range(0, 0, 0), text: '// palette\n' }] },
    { label: 'orange', more: [] },
  ] });
  // The text is another one, or the provider is gone.
  ask(2, { version: 7 });
  assert.deepEqual((await h.next('colorPresentations')).items, []);
  ask(3, { provider: 999 });
  assert.deepEqual((await h.next('colorPresentations')).items, []);
  // The formats of every language need no file.
  ask(4, { path: undefined, version: undefined, provider: -1, color: [0, 0.5, 1, 0.25] });
  const { items } = await h.next('colorPresentations');
  assert.deepEqual(items.map(item => item.label), ['rgba(0, 128, 255, 0.25)', 'hsla(210, 100%, 50%, 0.25)', '#0080ff40']);
  assert.deepEqual(items[2].edit, { range: place, text: '#0080ff40' });
  // Without a color it is the one around the selection, or black.
  ask(5, { color: undefined, provider: undefined, range: range(0, 20, 22) });
  const known = await h.next('colorPresentations');
  assert.deepEqual(known.found, { ...orange, provider });
  assert.deepEqual(known.items.map(item => item.label), ['rgba(1,0.4,0.2,1)', 'orange']);
  ask(6, { color: undefined, provider: undefined, range: range(0, 17, 22) });
  const black = await h.next('colorPresentations');
  assert.deepEqual([black.found, black.items[0].label], [undefined, 'rgb(0, 0, 0)']);
  ask(7, { path: undefined, version: undefined, color: undefined, provider: undefined, text: plain.text, range: range(1, 3, 3) });
  assert.deepEqual((await h.next('colorPresentations')).found, { ...plain.items[2], provider: -1 });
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
