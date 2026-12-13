import assert from 'node:assert/strict';
import { mkdirSync, renameSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { project, launch } from './helpers.mjs';

const copy = 'workbench.action.copyCanonicalUri';
const compare = 'workbench.action.compareEditSessionIdentities';

async function start(t) {
  const p = project(t);
  const roots = [{ path: p.root, name: 'First' }, { path: join(p.dir, 'second'), name: 'Second' }];
  mkdirSync(roots[1].path);
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(roots) };
  const h = await launch(t, p, 'test/identity-fixture');
  const control = (...args) => h.send({ type: 'command', id: 'test.identity', args });
  const mode = async value => {
    control('mode', value);
    assert.equal(await h.message(), 'done');
  };
  async function begin(id, index = 0, scheme = 'https') {
    h.command(id);
    const picker = await h.next('pick');
    h.result(picker, picker.items[index].handle);
    if (id === copy) h.result(await h.next('pick'), scheme);
    const consent = await h.next('modalMessage');
    assert.ok(consent.buttons.some(item => item.isCloseAffordance));
    h.result(consent, 0);
  }
  async function stop() {
    const logs = await h.stop();
    assert.doesNotMatch(logs, /private-id-/);
  }
  return { p, roots, h, control, mode, begin, stop };
}

test('canonical URIs use an explicitly selected resource, target and preview before clipboard approval', async t => {
  const { p, h, begin, control, stop } = await start(t);
  assert.ok(h.ready.builtinCommands.some(c => c.id === copy));
  assert.equal((await h.next('menus')).palette[copy], 0xffffffff);
  h.send({ type: 'document', active: true, version: 1, path: p.path, text: 'source', languageId: 'javascript' });
  await begin(copy, 0, 'Example+File');
  const preview = await h.next('modalMessage');
  assert.equal(preview.detail, 'example+file://example.invalid/some%20path');
  h.result(preview, 0);
  const write = await h.next('clipboard');
  assert.equal(write.operation, 'write');
  assert.equal(write.text, preview.detail);
  h.result(write);
  assert.match((await h.next('message')).text, /Copied/);
  control('events');
  assert.deepEqual(await h.message(), [['canonical', p.path, 'example+file']]);
  control('external');
  assert.equal(await h.message(), 'https://example.invalid/some%20path');
  control('command', copy);
  const picker = await h.next('pick');
  assert.deepEqual(picker.items.map(i => i.description), [p.path, p.root, join(p.dir, 'second')]);
  h.result(picker, 1);
  h.result(await h.next('pick'), 'https');
  h.result(await h.next('modalMessage'), 0);
  h.result(await h.next('modalMessage'), undefined, false);
  assert.equal(await h.message(), null);
  assert.ok(!h.pendingTypes().includes('clipboard') && !h.pendingTypes().includes('openExternal'));
  await stop();
});

test('edit identities activate on demand, await participants and distinguish exact, partial, zero and absent matches', async t => {
  const { h, control, begin, mode, stop } = await start(t);
  assert.ok(h.ready.builtinCommands.some(c => c.id === compare));
  await begin(compare);
  await h.next('extensionRuntime');
  assert.equal((await h.next('extensionRuntime')).event, 'onEditSession:file');
  h.result(await h.next('pick'), 1);
  assert.match((await h.next('message')).text, /partially match/);
  control('events');
  assert.deepEqual(await h.message(), ['will First', 'prepared First', 'identify First',
    'will Second', 'prepared Second', 'identify Second', 'compare']);
  for (const [value, index, expected] of [['Complete', 1, /identities match/], ['None', 1, /do not match/],
    ['absent', 1, /could not compare/], ['None', 0, /identities match/]]) {
    await mode(value);
    await begin(compare);
    h.result(await h.next('pick'), index);
    assert.match((await h.next('message')).text, expected);
  }
  await mode('missing');
  await begin(compare);
  assert.match((await h.next('message')).text, /could not identify/);
  await stop();
});

test('disposal cancels in-flight provider calls and will-create participants, then allows re-registration', async t => {
  const { h, control, mode, begin, stop } = await start(t);
  for (const stage of ['canonical', 'will', 'identify', 'compare']) {
    const id = stage === 'canonical' ? copy : compare;
    await mode(stage);
    await begin(id);
    if (stage === 'compare') h.result(await h.next('pick'), 1);
    assert.equal(await h.message(), 'waiting ' + stage);
    control('dispose');
    assert.deepEqual(new Set([await h.message(), await h.message()]), new Set(['done', 'cancelled ' + stage]));
    await begin(id);
    assert.match((await h.next('message')).text, /No extension/);
    control('register');
    assert.equal(await h.message(), 'done');
  }
  assert.ok(!h.pendingTypes().includes('clipboard') && !h.pendingTypes().includes('modalMessage'));
  await stop();
});

test('invalid schemes, refused consent, unsafe responses and replaced roots cannot write the clipboard', async t => {
  const { p, h, control, mode, begin, stop } = await start(t);
  for (const scheme of ['command', 'https:', 'javascript']) {
    h.command(copy);
    h.result(await h.next('pick'), 0);
    h.result(await h.next('pick'), scheme);
    assert.match((await h.next('message')).text, /valid/);
  }
  h.command(compare);
  h.result(await h.next('pick'), 0);
  h.result(await h.next('modalMessage'), undefined, false);
  control('events');
  assert.deepEqual(await h.message(), []);
  for (const value of ['wrong', 'credentials', 'missing']) {
    await mode(value);
    await begin(copy);
    assert.match((await h.next('message')).text, /no usable/);
  }
  await mode('normal');
  await begin(copy);
  const preview = await h.next('modalMessage');
  renameSync(p.root, join(p.dir, 'old'));
  mkdirSync(p.root);
  h.result(preview, 0);
  assert.match((await h.next('message')).text, /no longer trusted/);
  assert.ok(!h.pendingTypes().includes('clipboard'));
  await stop();
});

test('live workspace changes and superseding commands invalidate pending providers and folder pickers', async t => {
  const { h, roots, control, mode, begin, stop } = await start(t);
  await mode('canonical');
  await begin(copy);
  assert.equal(await h.message(), 'waiting canonical');
  h.send({ type: 'workspaceChanged', revision: 1, folders: [roots[1]] });
  assert.equal(await h.message(), 'cancelled canonical');
  h.command(compare);
  const old = await h.next('pick');
  assert.deepEqual(old.items.map(i => i.description), [roots[1].path]);
  h.command(copy);
  assert.equal((await h.next('dismissPick')).requestId, old.requestId);
  h.result(old, 0);
  h.result(await h.next('pick'), undefined, false);
  control('events');
  assert.deepEqual(await h.message(), [['canonical', roots[0].path, 'https']]);
  assert.ok(!h.pendingTypes().includes('modalMessage'));
  await stop();
});

test('workspaces without extensions declaring these proposals omit the two commands', async t => {
  const h = await launch(t, project(t));
  assert.ok(!h.ready.builtinCommands.some(c => c.id === copy || c.id === compare));
  await h.stop();
});
