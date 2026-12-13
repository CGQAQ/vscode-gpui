import assert from 'node:assert/strict';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function session(t) {
  const p = project(t);
  p.preload = './test/protocol-client/preload.mjs';
  p.env = { CODE_GPUI_NATIVE_POWER: '1', CODE_GPUI_CONTRACT_TEST: '1' };
  const h = await launch(t, p, 'test/protocol-client');
  const invoke = (...args) => h.send({ type: 'command', id: 'fixture.protocol', args });
  assert.equal((await h.next('power')).op, 'watch');
  return { h, invoke };
}

test('RPC client queries a live power blocker, then sees it disappear after disposal', async t => {
  const { h, invoke } = await session(t);
  invoke('blocker');
  for (const op of ['start', 'isStarted', 'stop']) {
    const request = await h.next('power');
    assert.equal(request.op, op);
    assert.equal(request.id, 1);
    h.result(request, true);
  }
  assert.deepEqual(await h.message(), [true, false]);
  assert.ok(!h.pendingTypes().includes('power'));
  await h.stop();
});

test('RPC client requests removal from a registered third-party account provider', async t => {
  const { h, invoke } = await session(t);
  invoke('account');
  assert.deepEqual(await h.message(), [1, ['fixture-id'], 0]);
  await h.stop();
});

test('unbatched RPC updates produce a complete test tree, failure, message and output', async t => {
  const { h, invoke } = await session(t);
  invoke('run');
  assert.equal(await h.message(), 'finished');
  for (;;) {
    const { snapshot } = await h.next('testing');
    if (snapshot.running || !snapshot.items.length) continue;
    const { items, output } = snapshot;
    assert.deepEqual(items.map(i => [i.label, i.depth, i.state]), [['Suite', 0, 'failed'], ['Sample', 1, 'failed']]);
    assert.equal(items[1].duration, 42);
    assert.match(output, /Output from test/);
    assert.match(output, /Sample: Mismatch\nExpected: abc\nActual: def/);
    break;
  }
  await h.stop();
});

test('RPC port candidates respect registration, source and remote process filters in the picker', async t => {
  const { h, invoke } = await session(t);
  for (const source of [0, 3, 2]) {
    invoke('ports', source);
    assert.deepEqual(await h.message(), [false, true, false]);
    h.command('remote.tunnel.forwardCommandPalette');
    const request = await h.next('pick');
    assert.deepEqual(request.items?.map(i => i.label), source === 3 ? ['Enter a port...', '127.0.0.1:8200'] : undefined);
    h.result(request, undefined, false);
  }
  await h.stop();
});
