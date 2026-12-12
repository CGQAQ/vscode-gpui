import assert from 'node:assert/strict';
import { join, resolve } from 'node:path';
import { writeFileSync } from 'node:fs';
import { test } from 'node:test';
import { project, launch, fileUri } from './helpers.mjs';

async function setup(t) {
  const p = project(t);
  const path = join(p.root, 'notes.txt');
  writeFileSync(path, 'saved');
  const h = await launch(t, p, resolve('test/scm-diff-fixture'));
  h.send({ type: 'document', path, version: 1, languageId: 'plaintext', text: 'unsaved', active: true, dirty: true });
  h.send({ type: 'scm', op: 'open' });
  async function until(check) {
    for (;;) {
      const { provider, handle } = await h.next('scm');
      if (check(provider)) return { provider, handle };
    }
  }
  const { handle, provider } = await until(p => p.groups.length);
  const [group] = provider.groups;
  const send = (op, overrides = {}) => h.send({ type: 'scm', handle, op, group: group.handle,
    resource: group.resources[0].handle, diffVersion: provider.diffVersion, ...overrides });
  send('select');
  return { h, send, path, provider, until, message: async () => (await h.next('message')).text };
}

test('primary and secondary SCM actions use the original URI with unsaved editor contents and preserve row commands', async t => {
  const { h, provider, path, send, message, until } = await setup(t);
  assert.equal(provider.primary, 'Working Tree');
  assert.equal(provider.secondary, 'Staged');
  send('resource');
  assert.equal(await message(), 'Inspected notes.txt');
  for (const [secondary, label] of [[false, 'Working Tree'], [true, 'Staged']]) {
    send('diff', { secondary });
    const result = await h.next('diff');
    assert.equal(result.title, 'notes.txt (' + label + ')');
    assert.match(result.original, /^fixture-base:.*\/notes.txt\?/);
    assert.equal(result.modified, fileUri(path));
    assert.equal(result.before, label + ' content\n');
    assert.equal(result.after, 'unsaved');
    h.result(result);
  }
  h.command('compare.noOriginal');
  const { provider: changed } = await until(p => p.diffVersion > provider.diffVersion);
  send('diff', { diffVersion: changed.diffVersion });
  assert.match(await message(), /No original version/);
  await h.stop();
});

test('active file command filters standalone providers by selector and root, and respects disposal', async t => {
  const { h, until, message } = await setup(t);
  h.command('compare.standalone');
  assert.equal(await message(), 'Registered');
  h.command('scm.openChanges');
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(item => item.label), ['Working Tree', 'Staged', 'Checkpoint']);
  h.result(pick, 2);
  const result = await h.next('diff');
  assert.equal(result.before, 'Checkpoint content\n');
  h.result(result);
  h.command('compare.disable');
  await until(p => !p.primary && !p.secondary);
  h.command('compare.unregister');
  h.command('scm.openChanges');
  assert.match(await message(), /No source control comparison/);
  await h.stop();
});

test('SCM status commands keep opaque arguments, reject stale invocations and cancel disposed provider lookups', async t => {
  const { h, provider, send, until, message } = await setup(t);
  const [branch] = provider.status;
  assert.equal(branch.text, 'main');
  assert.ok(branch.icon);
  assert.equal(branch.tooltip, 'Switch branch');
  assert.equal(branch.arguments, undefined);
  h.command('compare.replaceStatus');
  const { provider: next } = await until(p => p.status[0].text === 'next');
  send('status', { index: 0, statusVersion: provider.statusVersion });
  send('resource');
  assert.equal(await message(), 'Inspected notes.txt');
  send('status', { index: 0, statusVersion: next.statusVersion });
  assert.equal(await message(), 'Branch for Fixture SCM');
  h.command('compare.clearStatus');
  await until(p => !p.status.length);
  h.command('compare.pending');
  const { provider: pending } = await until(p => p.primary === 'Pending');
  send('diff');
  send('resource');
  assert.equal(await message(), 'Inspected notes.txt');
  send('diff', { diffVersion: pending.diffVersion });
  assert.equal(await message(), 'Looking up original');
  h.command('compare.dispose');
  await until(p => !p);
  assert.equal(await message(), 'Lookup cancelled');
  await h.stop();
});
