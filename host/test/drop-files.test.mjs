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
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(i => i.label), ['Insert file info', 'Insert Paths', 'Insert Relative Paths']);
  assert.equal(pick.items[0].description, 'file.details');
  h.result(pick, 0);
  const edit = await h.next('edit');
  assert.equal(edit.text, '// dropped\n😀[2] first #1.png:128,moon 🌕.png:129x');
  assert.equal(edit.tabstops[0].start, 17);
  h.result(edit);
  await h.stop();
});

test('a drop without a question takes the first way', async t => {
  const { h, drop } = await setup(t, 'first.png');
  h.send({ ...drop, chooses: false });
  const edit = await h.next('edit');
  assert.equal(edit.text, '// dropped\n😀[2] first.png:128x');
  h.result(edit);
  await h.stop();
});

test('a superseded drop cancels delayed providers and closes obsolete pickers', async t => {
  const { h, drop, doc } = await setup(t, 'wait');
  h.send(drop);
  assert.equal(await h.message(), 'waiting');
  h.send({ ...doc, version: 2, text: 'new' });
  assert.equal(await h.message(), 'cancelled');
  writeFileSync(doc.path, 'x');
  h.send({ ...drop, version: 2, paths: [doc.path] });
  const picker = await h.next('pick');
  h.send({ ...doc, version: 3, text: 'late' });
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
  h.send(drop);
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(i => i.description), ['uri.path.absolute', 'uri.path.relative']);
  h.result(pick, 1);
  const edit = await h.next('edit');
  assert.equal(edit.text, '😀$1.txtx');
  assert.deepEqual(edit.tabstops.map(s => s.index), [0]);
  h.result(edit);
  await h.stop();
});

test('a large file remains available for path insertion when the byte provider hits the transfer limit', async t => {
  const { h, drop } = await setup(t, 'large.png');
  truncateSync(drop.paths[0], 16 * 1024 * 1024 + 1);
  h.send(drop);
  assert.match((await h.next('message')).text, /16 MiB/);
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(item => item.label), ['Insert Path', 'Insert Relative Path']);
  h.result(pick, 1);
  const edit = await h.next('edit');
  assert.equal(edit.text, '😀large.pngx');
  h.result(edit);
  // Code OSS also logs the rejected file.data() call to the host console.
  await h.stop(/Error: Transferred files exceed 16 MiB/);
});
