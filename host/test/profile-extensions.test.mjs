import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function start(t) {
  const p = project(t);
  mkdirSync(join(p.dir, 'state'));
  writeFileSync(join(p.dir, 'state', 'settings.json'), '{"editor.tabSize":6}');
  return { h: await launch(t, p), file: join(p.dir, 'saved.code-profile') };
}

async function choose(h, file, importing, installed, ok = true) {
  h.command('workbench.profiles.actions.' + (importing ? 'importProfile' : 'exportProfile'));
  h.result(await h.next('pick'), 0);
  h.result(await h.next('fileDialog'), importing ? [file] : file);
  if (installed) h.result(await h.next('profileExtensions'), installed, ok);
}

async function agree(h, handles) {
  h.result(await h.next('pick'), handles);
  const modal = await h.next('modalMessage');
  h.result(modal, modal.buttons[0].handle);
  return modal.detail.trim().split('\n');
}

const save = (file, extensions, extra = {}) => writeFileSync(file,
  JSON.stringify({ name: 'Saved', extensions: JSON.stringify(extensions), ...extra }));
const item = (id, extra = {}) => ({ identifier: { id, uuid: '1f6c' }, displayName: 'The ' + id, ...extra });

test('an exported profile names the extensions that the user chose, as Code OSS does', async t => {
  const { h, file } = await start(t);
  await choose(h, file, false, [
    { id: 'demo.plain', name: 'Plain\u202e\n one' },
    { id: 'demo.off', name: 'Off', disabled: true, preRelease: true, version: '1.2.3' },
    { id: 'demo.early', name: '', preRelease: true, version: null, everywhere: true },
    { id: 'demo.secret', name: 'Not chosen' }, { id: '../demo', name: 'No ID' }, null,
  ]);
  const picker = await h.next('pick');
  assert.ok(picker.items.every(row => !row.picked));
  assert.deepEqual(picker.items.map(row => [row.label, row.description]), [
    ['editor.tabSize', '6'],
    ['Extension demo.plain', 'Plain one'],
    ['Extension demo.off', 'Off, off, only 1.2.3'],
    ['Extension demo.early', 'pre-release, all profiles'],
    ['Extension demo.secret', 'Not chosen'],
  ]);
  h.result(picker, [1, 2, 3]);
  const modal = await h.next('modalMessage');
  assert.match(modal.detail, /^Extension demo\.plain = Plain one\n/);
  h.result(modal, modal.buttons[0].handle);
  assert.match((await h.next('message')).text, /exported/);
  const profile = JSON.parse(readFileSync(file, 'utf8'));
  assert.deepEqual(Object.keys(profile), ['name', 'extensions']);
  assert.deepEqual(JSON.parse(profile.extensions), [
    { identifier: { id: 'demo.plain' }, displayName: 'Plain one', applicationScoped: false },
    { identifier: { id: 'demo.off' }, displayName: 'Off', disabled: true, version: '1.2.3', applicationScoped: false },
    { identifier: { id: 'demo.early' }, displayName: 'demo.early', preRelease: true, applicationScoped: true },
  ]);
  await h.stop();
});

test('an import only hands the names of missing extensions to the workbench', async t => {
  const { h, file } = await start(t);
  save(file, [item('demo.one'), item('Demo.Here'), item('demo.off', { disabled: true }), item('demo.two'),
    item('demo.one'), item('../../demo'), item('demo.one;rm'), {}, null],
  { settings: JSON.stringify({ settings: '{"editor.tabSize":2}' }) });
  await choose(h, file, true, [{ id: 'demo.here', name: 'Here' }]);
  const picker = await h.next('pick');
  assert.match(picker.placeholder, /import\. 1 extension is off in the profile and left out\.$/);
  assert.deepEqual(picker.items.map(row => [row.label, row.description]), [
    ['editor.tabSize', '6 → 2'], ['Extension demo.one', 'The demo.one'], ['Extension demo.two', 'The demo.two'],
  ]);
  h.result(picker, [0, 2]);
  const modal = await h.next('modalMessage');
  assert.ok(!h.pendingTypes().includes('installExtensions'));
  h.result(modal, modal.buttons[0].handle);
  assert.deepEqual((await h.next('installExtensions')).ids, ['demo.two']);
  assert.match((await h.next('message')).text, /imported/);

  // Only extensions: the question of the workbench is the answer.
  await choose(h, file, true, []);
  assert.deepEqual(await agree(h, [0, 1]), ['Extension demo.one = The demo.one', 'Extension Demo.Here = The Demo.Here']);
  assert.deepEqual((await h.next('installExtensions')).ids, ['demo.one', 'Demo.Here']);
  assert.ok(!h.pendingTypes().includes('message'));

  // Without extensions in the file nobody is asked about them.
  writeFileSync(file, '{"name":"Saved"}');
  await choose(h, file, true);
  assert.match((await h.next('message')).text, /No eligible/);
  await h.stop();
});

test('a malformed list or answer installs nothing', async t => {
  const { h, file } = await start(t);
  for (const extensions of ['{"private":1}', '[{"private":', 7]) {
    writeFileSync(file, JSON.stringify({ name: 'Saved', extensions }));
    await choose(h, file, true);
    const { text } = await h.next('error');
    assert.match(text, /Could not import/);
    assert.doesNotMatch(text, /private/);
  }
  save(file, [item('demo.one')]);
  await choose(h, file, true, null);
  h.result(await h.next('profileExtensions'), undefined, false);
  assert.match((await h.next('error')).text, /Could not import/);
  assert.ok(!h.pendingTypes().includes('installExtensions'));
  await h.stop();
});
