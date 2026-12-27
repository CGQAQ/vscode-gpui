import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const sample = 'function greet() {}\n';
const pos = character => ({ line: 0, character });
const select = { line: 0, title: 'Select greet', tooltip: 'Select the function name' };
const end = { line: 0, title: 'Go to end' };
const lazy = [true, 9, false, null, null, false];
const resolved = [true, 9, true, select.title, 'test.selectLens', true];
const eager = [true, 19, true, end.title, 'test.selectLens', true];

async function setup(t, text = sample, settings) {
  const p = project(t);
  if (settings) {
    mkdirSync(resolve(p.root, '.vscode'));
    writeFileSync(resolve(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  }
  const h = await launch(t, p, resolve('test/lens-fixture'));
  const doc = { type: 'document', path: resolve(p.root, 'lenses.js'), version: 1, text,
    active: true, dirty: true, languageId: 'javascript', explicitLanguage: true };
  h.send(doc);
  assert.equal((await h.next('refreshCodeLenses')).enabled, true);
  const request = (session, file = doc, compared) =>
    h.send({ type: 'codeLenses', session, path: file.path, version: file.version, compared });
  async function lenses(session, file = doc, compared) {
    request(session, file, compared);
    const reply = await h.next('codeLenses');
    assert.equal(reply.session, session);
    assert.equal(reply.path, file.path);
    assert.equal(reply.version, file.version);
    return reply.items;
  }
  async function wait(session, phase) {
    h.send({ type: 'command', id: 'test.pauseLenses', args: [phase] });
    assert.equal(await h.message(), 'armed');
    request(session);
    assert.equal(await h.message(), 'waiting');
  }
  const run = (session, index) => h.send({ type: 'runCodeLens', session, index });
  const dismiss = session => h.send({ type: 'dismissCodeLenses', session });
  const api = (...args) => h.send({ type: 'command', id: 'test.lensesApi', args });
  async function selection(from, to) {
    assert.deepEqual(await h.next('selection'), {
      type: 'selection', path: doc.path, version: doc.version, secondary: [], anchor: pos(from), activePosition: pos(to),
    });
  }
  return { h, doc, lenses, wait, run, dismiss, api, selection };
}

test('native CodeLens resolves and orders commands and retains their original typed arguments across clicks', async t => {
  const { h, lenses, run, selection } = await setup(t);
  assert.deepEqual(await lenses(1), [select, end]);
  run(1, 0);
  await selection(9, 14);
  run(1, 1);
  await selection(19, 19);
  run(1, 0);
  await selection(9, 14);
  await h.stop();
});

test('public CodeLens API preserves lazy lenses, applies the resolve count and leaves native commands alive', async t => {
  const { h, api, lenses, run, selection } = await setup(t);
  await lenses(1);
  api();
  assert.deepEqual(await h.message(), [lazy, eager]);
  api(0);
  assert.deepEqual(await h.message(), [eager]);
  api(1);
  assert.deepEqual(await h.message(), [eager, resolved]);
  run(1, 0);
  await selection(9, 14);
  await h.stop();
});

test('CodeLens refresh, replacement, dismissal and edits invalidate stale commands', async t => {
  const { h, doc, lenses, dismiss, run, selection } = await setup(t);
  await lenses(1);
  h.command('test.changeLenses');
  assert.equal((await h.next('refreshCodeLenses')).enabled, true);
  run(1, 0);
  assert.deepEqual(await lenses(2), [{ ...select, title: 'Select function name' }, end]);
  await lenses(3);
  run(2, 0);
  dismiss(3);
  run(3, 0);
  await lenses(4);
  h.send(Object.assign(doc, { version: 2, text: sample + '\n' }));
  run(4, 0);
  await lenses(5);
  dismiss(4);
  run(5, '0');
  run(5, -1);
  run(5, 1);
  await selection(19, 19);
  h.command('test.removeLenses');
  assert.equal((await h.next('refreshCodeLenses')).enabled, false);
  assert.deepEqual(await lenses(6), []);
  await h.stop();
});

test('independent CodeLens requests across editors cancel during both provision and resolution', async t => {
  const { h, doc, lenses, wait, dismiss } = await setup(t);
  await wait(1, 'resolve');
  const other = { ...doc, path: resolve(doc.path, '..', 'other', 'lenses.js'), active: false,
    text: '// 🐈\r\n' + sample };
  h.send(other);
  assert.deepEqual(await lenses(2, other), [{ ...select, line: 1 }, { ...end, line: 1 }]);
  dismiss(1);
  assert.equal(await h.message(), 'cancelled');
  await wait(3, 'provide');
  assert.deepEqual(await lenses(4), [select, end]);
  assert.equal(await h.message(), 'cancelled');
  await wait(5, 'resolve');
  h.send({ type: 'close', path: doc.path });
  assert.equal(await h.message(), 'cancelled');
  await h.stop();
});

test('language-specific CodeLens settings leave background extension queries enabled', async t => {
  const { h, doc, lenses, api } = await setup(t, sample, {
    'editor.codeLens': true, '[javascript]': { 'editor.codeLens': false },
  });
  assert.deepEqual(await lenses(1), []);
  // Comparisons ask only if their own setting is on.
  assert.deepEqual(await lenses(2, doc, true), [select, end]);
  const other = { ...doc, path: resolve(doc.path, '..', 'other', 'lenses.js'), active: false };
  mkdirSync(resolve(other.path, '..'));
  writeFileSync(other.path, sample);
  api(1, other.path);
  assert.deepEqual(await h.message(), [eager, resolved]);
  assert.ok(!h.pendingTypes().includes('open'));
  await h.stop();
});

test('native CodeLens validation skips invalid ranges and unmatched files, and keeps plain texts', async t => {
  const { h, doc, lenses } = await setup(t, '🐈abc');
  assert.deepEqual(await lenses(1), [{ line: 0, title: 'no command', plain: true }, { line: 0, title: 'jump to name' }]);
  const other = { ...doc, path: resolve(doc.path, '..', 'different.js'), active: false };
  h.send(other);
  assert.deepEqual(await lenses(2, other), []);
  await h.stop();
});

test('native CodeLens bounds the number of commands, titles and tooltips', async t => {
  const { h, lenses } = await setup(t, 'many');
  const items = await lenses(1);
  assert.equal(items.length, 500);
  assert.equal(items[0].title.length, 256);
  assert.equal(items[0].tooltip.length, 1024);
  await h.stop();
});
