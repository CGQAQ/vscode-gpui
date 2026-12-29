import assert from 'node:assert/strict';
import { test } from 'node:test';
import { writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const extension = resolve('test/editor-limits-fixture');

async function setup(t, files) {
  const p = project(t);
  const h = await launch(t, p, extension);
  const paths = Object.entries(files).map(([name, text]) => {
    const path = join(p.root, name);
    writeFileSync(path, text);
    h.send({ type: 'document', path, languageId: 'plaintext', active: true, dirty: false, text, version: 1 });
    return path;
  });
  return { h, paths };
}

test('an editor with a limit opens larger files only when somebody chooses it', async t => {
  const { h, paths: [small, large] } = await setup(t, { 'small.note': 'a'.repeat(1024), 'large.note': 'é'.repeat(513) });
  h.send({ type: 'openEditor', path: small, auto: true });
  const panel = await h.next('panel');
  assert.equal(panel.custom.path, small);
  h.send({ type: 'openEditor', path: large, auto: true });
  const { level, silent, text } = await h.next('message');
  assert.deepEqual([level, silent, text], ['info', true, 'Opened this file in the Text Editor because it is larger than 1.00KB, ' +
    'the limit for the Small Notes. Use Reopen Editor With to open it in the Small Notes anyway.']);
  h.send({ type: 'openEditor', path: large, auto: true, wanted: 'limits.small' });
  assert.equal((await h.next('message')).silent, true);
  assert.ok(!h.pendingTypes().includes('panel'));
  h.send({ type: 'openEditor', path: large, viewType: 'limits.small' });
  assert.equal((await h.next('panel')).custom.path, large);
  await h.stop();
});

test('an editor with a condition is there while the condition is met', async t => {
  const { h, paths: [path] } = await setup(t, { 'one.flag': 'x' });
  const told = async () => {
    const { types, more } = await h.next('editorTypes');
    return [types.map(({ id }) => id).filter(id => id.startsWith('limits.')), more];
  };
  // The window waits until it is clear which editors there are.
  assert.deepEqual(await told(), [['limits.small'], true]);
  h.send({ type: 'conditions', values: {} });
  assert.deepEqual(await told(), [['limits.small'], undefined]);
  h.send({ type: 'openEditor', path, auto: true });
  h.send({ type: 'openEditor', path, auto: true, wanted: 'limits.switch' });
  h.send({ type: 'openEditor', path, pick: true });
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(({ label }) => label), ['Text Editor']);
  h.result(pick, 0, false);
  assert.ok(!h.pendingTypes().includes('panel'));
  h.command('limits.turnOn');
  assert.deepEqual(await told(), [['limits.small', 'limits.switch'], undefined]);
  h.send({ type: 'openEditor', path, auto: true });
  assert.equal((await h.next('panel')).custom.viewType ?? 'limits.switch', 'limits.switch');
  await h.stop();
});
