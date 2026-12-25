import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function fixture(t, settings) {
  const p = project(t);
  if (settings) {
    mkdirSync(join(p.root, '.vscode'));
    writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  }
  mkdirSync(join(p.root, 'src'));
  const h = await launch(t, p, resolve('test/resource-fixture'));
  h.send({ type: 'document', path: p.path, text: 'unsaved', languageId: 'javascript', version: 7, dirty: true, active: true });
  return { h, p, run: mode => h.send({ type: 'command', id: 'test.resources', args: [mode] }),
    generated: join(p.root, 'generated.txt'), moved: join(p.root, 'src', 'moved.txt') };
}

test('file edits follow renames and use dirty text, BOMs, UTF-16 positions and initial bytes', async t => {
  const { h, p, generated, moved } = await fixture(t);
  h.command('test.resources');
  const request = await h.next('resourceEdit');
  assert.deepEqual(request.operations, [
    { operation: 'rename', path: p.path, newPath: moved },
    { operation: 'create', path: generated, contents: Buffer.from('\uFEFF😀 base\r\n').toString('base64') },
  ]);
  assert.deepEqual(request.changes, [
    { path: moved, version: 7, text: 'pre post unsaved' },
    { path: generated, original: '\uFEFF😀 base\r\n', text: '😀 new base\r\n' },
  ]);
  assert.equal(request.snapshots[0].version, 7);
  assert.match(request.snapshots[0].digest, /^[a-f0-9]{64}$/);
  assert.equal(readFileSync(p.path, 'utf8'), 'source');
  h.result(request, null, false);
  assert.equal((await h.message()).resourceEdit, false);
  await h.stop();
});

test('folder renames carry staged child edits and snapshot late edits under the old path', async t => {
  const { h, p, run } = await fixture(t);
  const src = join(p.root, 'src'), dest = join(p.root, 'renamed');
  writeFileSync(join(src, 'a.txt'), 'first');
  writeFileSync(join(src, 'b.txt'), 'second');
  run('folder');
  const request = await h.next('resourceEdit');
  assert.deepEqual(request.operations, [{ operation: 'rename', path: src, newPath: dest }]);
  assert.deepEqual(request.changes, [
    { path: join(dest, 'a.txt'), original: 'first', text: 'after before first' },
    { path: join(dest, 'b.txt'), original: 'second', text: 'after second' },
  ]);
  assert.match(request.snapshots.find(s => s.path === src).directory, /^\d+:\d+$/);
  assert.deepEqual(request.snapshots.filter(s => s.digest).map(s => s.path), [join(src, 'a.txt'), join(src, 'b.txt')]);
  h.result(request, null, false);
  assert.equal((await h.message()).resourceEdit, false);
  // A folder goes as a whole, which the window does.
  run('deleteFolder');
  const whole = await h.next('discardFile');
  assert.deepEqual([whole.path, whole.trash], [src, true]);
  h.result(whole, 'Canceled', false);
  assert.equal((await h.message()).resourceEdit, false);
  await h.stop();
});

test('collisions and missing files are found before anything changes, and deleted files go to the bin', async t => {
  const { h, p, run, generated, moved } = await fixture(t);
  writeFileSync(generated, 'keep');
  for (const mode of ['conflict', 'ignore']) {
    run(mode);
    assert.equal((await h.message()).resourceEdit, mode === 'ignore');
  }
  run('confirm');
  h.result(await h.next('refactorPreview'), null, false);
  assert.equal((await h.message()).resourceEdit, false);
  // The unsaved text of the editor goes along, wherever the file goes.
  run('outside');
  const out = await h.next('moveFile');
  assert.deepEqual([out.path, out.newPath], [p.path, join(p.dir, 'escape')]);
  h.result(out, 'No.', false);
  assert.equal((await h.message()).resourceEdit, false);
  for (const [mode, path] of [['delete', generated], ['deleteMoved', moved]]) {
    run(mode);
    const request = await h.next('resourceEdit');
    assert.deepEqual(request.operations.at(-1), { operation: 'delete', path, replaced: false });
    h.result(request, null, false);
    assert.equal((await h.message()).resourceEdit, false);
  }
  run('overwrite');
  const request = await h.next('resourceEdit');
  assert.deepEqual(request.operations, [
    { operation: 'delete', path: generated, replaced: true },
    { operation: 'create', path: generated, contents: 'AAH/' },
  ]);
  h.result(request, null);
  assert.equal((await h.message()).resourceEdit, true);
  assert.equal(readFileSync(generated, 'utf8'), 'keep');
  await h.stop();
});

test('Explorer file listeners propose preflight edits and support review, skip and cancellation', async t => {
  const { h, p, generated, moved } = await fixture(t);
  const path = join(p.root, 'refs.txt');
  writeFileSync(path, '\uFEFFreferences\r\n');
  h.command('test.participants');
  assert.equal(await h.message(), 'listening');
  let session = 0;
  const prepare = async operation => {
    h.send({ type: 'prepareFileOperation', session: ++session, operation, path: generated, newPath: moved });
    assert.equal((await h.next('fileOperationReview')).session, session);
    const review = await h.next('pick');
    assert.equal(review.items[0].description, 'Workspace resource test');
    return review;
  };
  h.result(await prepare('rename'), 3);
  const details = await h.next('pick');
  assert.match(details.items[0].label, /refs.txt:1:1/);
  assert.match(details.items[0].description, /renaming moved.txt/);
  h.result(details, null, false);
  h.result(await h.next('pick'), 1);
  const reply = await h.next('fileOperationReady');
  assert.equal(reply.session, session);
  assert.deepEqual(reply.changes, [{ path, original: '\uFEFFreferences\r\n', text: 'renaming moved.txt\r\nreferences\r\n' }]);
  h.result(await prepare('create'), 0);
  assert.deepEqual((await h.next('fileOperationReady')).changes, []);
  h.result(await prepare('delete'), null, false);
  assert.equal((await h.next('fileOperationReady')).changes, undefined);
  assert.equal(readFileSync(path, 'utf8'), '\uFEFFreferences\r\n');
  // The answer can be kept, until a command forgets it.
  const always = await prepare('rename');
  assert.equal(always.items[2].label, 'Always Apply Additional Edits');
  h.result(always, 4);
  assert.equal((await h.next('fileOperationReady')).changes.length, 1);
  h.send({ type: 'prepareFileOperation', session: ++session, operation: 'rename', path: generated, newPath: moved });
  const kept = await h.next('fileOperationReady');
  assert.deepEqual([kept.session, kept.changes.length], [session, 1]);
  h.command('files.participants.resetChoice');
  h.result(await prepare('rename'), 0);
  assert.deepEqual((await h.next('fileOperationReady')).changes, []);
  await h.stop();
});

test('WorkspaceEdit groups file events and commits participant text with the same snapshot', async t => {
  const { h, p, run } = await fixture(t);
  const path = join(p.root, 'refs.txt');
  writeFileSync(path, 'refs');
  h.command('test.participants');
  assert.equal(await h.message(), 'listening');
  run('batch');
  h.result(await h.next('pick'), 1);
  const request = await h.next('resourceEdit');
  assert.equal(request.operations.length, 2);
  assert.deepEqual(request.changes, [{ path, text: 'creating first,second\nrefs', original: 'refs' }]);
  h.result(request, null, false);
  assert.equal((await h.message()).resourceEdit, false);
  run('batch');
  h.result(await h.next('pick'), 2);
  assert.equal((await h.message()).resourceEdit, false);
  await h.stop();
});

test('unresponsive waitUntil listeners time out and leave other requests usable', async t => {
  const { h, p } = await fixture(t, { 'files.participants.timeout': 500 });
  h.command('test.participants');
  assert.equal(await h.message(), 'listening');
  h.send({ type: 'prepareFileOperation', session: 81, operation: 'create', path: join(p.root, 'timeout') });
  assert.deepEqual(await h.next('fileOperationReady'), { type: 'fileOperationReady', session: 81, changes: [] });
  await h.stop();
});
