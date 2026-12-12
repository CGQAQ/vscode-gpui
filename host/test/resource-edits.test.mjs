import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function fixture(t) {
  const p = project(t);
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

test('file collisions, missing files and out-of-root edits are decided before mutation', async t => {
  const { h, run, generated } = await fixture(t);
  writeFileSync(generated, 'keep');
  for (const mode of ['outside', 'conflict', 'ignore']) {
    run(mode);
    assert.equal((await h.message()).resourceEdit, mode === 'ignore');
  }
  for (const mode of ['confirm', 'delete', 'deleteMoved', 'overwrite']) {
    run(mode);
    const prompt = await h.next('pick');
    assert.equal(prompt.items[0].label, 'Cancel');
    if (mode === 'deleteMoved') assert.ok(prompt.items[1].label.startsWith('Delete ' + generated));
    h.result(prompt, 0);
    assert.equal((await h.message()).resourceEdit, false);
  }
  run('overwrite');
  h.result(await h.next('pick'), 1);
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
