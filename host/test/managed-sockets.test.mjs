import assert from 'node:assert/strict';
import { mkdirSync, renameSync } from 'node:fs';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const command = 'workbench.action.remote.checkManagedConnection';
async function setup(t) {
  const h = await launch(t, project(t), 'test/managed-fixture');
  assert.ok(h.ready.builtinCommands.some(c => c.id === command));
  async function target(name) {
    h.command(command);
    const input = await h.next('pick');
    assert.equal(input.title, 'Check Managed Connection');
    assert.match(input.placeholder, /local\.managed/);
    h.result(input, name);
  }
  async function approve(name, choice = 1) {
    await target(name);
    const prompt = await h.next('modalMessage');
    assert.ok(prompt.detail.includes('Resolver local.managed'));
    assert.ok(prompt.detail.includes('Target sample+' + name));
    assert.ok(prompt.buttons[0].isCloseAffordance);
    h.result(prompt, choice);
    if (choice === 1) return await progress(false);
  }
  async function progress(done) {
    for (;;) {
      const item = await h.next('progress');
      if (item.done === done) return item;
    }
  }
  async function log(op = 'state') {
    h.send({ type: 'command', id: 'test.managed', args: [op] });
    return await h.message();
  }
  const stop = async () => assert.doesNotMatch(await h.stop(), /private-/);
  return { h, log, target, approve, progress, stop };
}

test('managed authority activates on approval, verifies a fragmented upgrade, drains and closes', async t => {
  const { h, log, approve, progress, stop } = await setup(t);
  for (let i = 1; i <= 2; i++) {
    const job = await approve('sample');
    assert.ok(job.cancellable);
    assert.match((await h.next('message')).text, /Managed connection verified by local.managed/);
    assert.equal((await progress(true)).id, job.id);
    assert.deepEqual(await log(), [['resolve', 'sample', i], 'open', 'send', 'drain', 'end']);
  }
  await stop();
});

test('declined, nested or extension-initiated attempts never call a resolver', async t => {
  const { h, log, target, approve, stop } = await setup(t);
  for (const name of ['a@b', 'a%40b', 'https://invalid.test', 'x+y', 'a\nb']) {
    await target(name);
    assert.match((await h.next('message')).text, /Enter one target/);
  }
  await approve('declined', 0);
  assert.deepEqual(await log('extension'), []);
  assert.ok(!h.pendingTypes().includes('pick'));
  await stop();
});

test('replacing the workspace while the confirmation is visible invalidates the connection', async t => {
  const p = project(t);
  const h = await launch(t, p, 'test/managed-fixture');
  h.command(command);
  h.result(await h.next('pick'), 'sample');
  const review = await h.next('modalMessage');
  renameSync(p.root, p.root + '-earlier');
  mkdirSync(p.root);
  h.result(review, 1);
  assert.match((await h.next('message')).text, /trust changed/);
  h.command('test.managed');
  assert.deepEqual(await h.message(), []);
  await h.stop();
});

test('unavailable transports, rejected upgrades, half-close and errors fail without leaking details', async t => {
  const { h, log, approve, progress, stop } = await setup(t);
  for (const name of ['bad', 'ordinary', 'half', 'close', 'invalid', 'reject', 'oversize', 'failed', 'stall']) {
    await approve(name);
    const notice = await h.next('message');
    assert.equal(notice.level, 'warn', name);
    assert.doesNotMatch(notice.text, /private-/);
    await progress(true);
    const calls = await log();
    assert.equal(calls[0][1], name);
    if (name === 'bad' || name === 'ordinary') assert.equal(calls.length, 1);
    else assert.equal(calls.filter(c => c === 'end').length, name === 'close' ? 0 : 1);
  }
  await stop();
});

test('cancellation retires late opens, replacement and resolver disposal close the live transport', async t => {
  const { h, log, approve, progress, stop } = await setup(t);
  const check = await approve('delay');
  assert.equal(await h.message(), 'opening');
  h.send({ type: 'cancelProgress', id: check.id });
  await progress(true);
  await log('resume');
  assert.deepEqual(await log(), ['end']);
  for (const op of ['replace', 'dispose']) {
    await approve('wait');
    assert.equal(await h.message(), 'waiting');
    const actions = await log(op);
    await progress(true);
    assert.equal(actions.concat(await log()).filter(a => a === 'end').length, 1);
  }
  await stop();
});
