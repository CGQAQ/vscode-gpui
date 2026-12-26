import assert from 'node:assert/strict';
import { truncateSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function setup(t, ...names) {
  const p = project(t);
  const paths = names.map((name, i) => {
    const file = join(p.root, name);
    writeFileSync(file, Buffer.from([128 + i, 0, 255]));
    return file;
  });
  const h = await launch(t, p, resolve('test/drop-fixture'));
  const doc = { type: 'document', path: p.path, text: '😀x', version: 1, languageId: 'javascript', active: true, dirty: false };
  h.send(doc);
  const drop = { type: 'dropFiles', path: p.path, version: 1, position: { line: 0, character: 2 }, paths };
  return { doc, drop, h, p };
}

test('a file drop exposes URI lists, binary bytes and a UTF-16 position, then resolves edits with the snippet', async t => {
  const { h, drop } = await setup(t, 'first #1.png', 'moon 🌕.png');
  h.send(drop);
  const edit = await h.next('edit');
  assert.equal(edit.text, '// dropped\n😀[2] first #1.png:128,moon 🌕.png:129x');
  assert.equal(edit.tabstops[0].start, 17);
  h.result(edit);
  await h.stop();
  assert(!h.pendingTypes().includes('transferChoices'));
});

test('a symbol tells extensions its place, and its file becomes the path', async t => {
  const { doc, h, drop } = await setup(t, 'first.png');
  const symbol = { ...drop, part: '3,1-5,2' };
  h.send({ ...symbol, preferences: ['uri.path.relative'] });
  const path = await h.next('edit');
  assert.equal(path.text, '😀first.pngx');
  h.result(path);
  h.send({ ...doc, version: 2 });
  h.send({ ...symbol, version: 2 });
  const edit = await h.next('edit');
  assert.equal(edit.text, '// dropped\n😀[2] first.png:128,3,1-5,2x');
  h.result(edit);
  await h.stop();
});

test('a drop follows the preferences, and then takes the other ways', async t => {
  const { doc, h, drop } = await setup(t, 'first.png');
  h.send({ ...drop, chooses: true, preferences: ['missing', 'uri.path.relative'] });
  const edit = await h.next('edit');
  assert.equal(edit.text, '😀first.pngx');
  h.result(edit);
  const { path, drop: dropped } = await h.next('transferChoices');
  assert.deepEqual([path, dropped], [doc.path, true]);
  h.send({ ...doc, version: 2, text: edit.text });
  h.send({ type: 'changeTransfer', path, version: 1 });
  h.send({ type: 'changeTransfer', path, version: 2 });
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(i => i.label),
    ['Insert file info', 'Insert Relative Path', 'Insert Path', 'Configure preferred drop action...']);
  assert.deepEqual(pick.items.map(i => i.description === 'current'), [false, true, false, false]);
  h.result(pick, 0);
  const undo = await h.next('nativeCommand');
  assert.equal(undo.id, 'undo');
  h.send({ ...doc, version: 3 });
  h.result(undo);
  const other = await h.next('edit');
  assert.equal(other.text, '// dropped\n😀[2] first.png:128x');
  h.result(other);
  await h.next('transferChoices');
  await h.stop();
});

test('a superseded drop cancels delayed providers and closes obsolete pickers', async t => {
  const { h, drop, doc } = await setup(t, 'wait');
  h.send(drop);
  assert.equal(await h.message(), 'waiting');
  h.send({ ...doc, version: 2, text: 'new' });
  assert.equal(await h.message(), 'cancelled');
  writeFileSync(doc.path, 'x');
  h.send({ ...drop, version: 2, paths: [doc.path], chooses: true });
  const edit = await h.next('edit');
  h.result(edit);
  await h.next('transferChoices');
  h.send({ ...doc, version: 3, text: edit.text });
  h.send({ type: 'changeTransfer', path: doc.path, version: 3 });
  const picker = await h.next('pick');
  h.send({ ...doc, version: 4, text: 'late' });
  assert.equal((await h.next('dismissPick')).requestId, picker.requestId);
  h.result(picker, 0);
  await h.stop();
});

test('dropping a literal path does not expand snippets or change the wrong document', async t => {
  const { h, drop, p } = await setup(t, '$1.txt');
  h.command('test.dropOff');
  assert.equal(await h.message(), 'disposed');
  h.send({ ...drop, version: 2 });
  h.send({ ...drop, path: join(p.root, 'other.js') });
  h.send({ ...drop, preferences: ['uri.path.relative'] });
  const edit = await h.next('edit');
  assert.equal(edit.text, '😀$1.txtx');
  assert.deepEqual(edit.tabstops.map(s => s.index), [0]);
  h.result(edit);
  await h.stop();
});

test('a large file remains available for path insertion when the byte provider hits the transfer limit', async t => {
  const { h, drop } = await setup(t, 'large.png');
  truncateSync(drop.paths[0], 16 * 1024 * 1024 + 1);
  h.send({ ...drop, preferences: ['uri.path.relative'] });
  assert.match((await h.next('message')).text, /16 MiB/);
  const edit = await h.next('edit');
  assert.equal(edit.text, '😀large.pngx');
  h.result(edit);
  // Code OSS also logs the rejected file.data() call to the host console.
  await h.stop(/Error: Transferred files exceed 16 MiB/);
});
