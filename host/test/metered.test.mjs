import assert from 'node:assert/strict';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

test('extensions know from the start whether the connection costs by volume, and hear about changes', async t => {
  const p = project(t);
  p.env = { CODE_GPUI_METERED: '1' };
  const h = await launch(t, p, 'test/metered-fixture');
  const ask = () => { h.send({ type: 'command', id: 'demo.metered', args: [] }); return h.message(); };
  assert.deepEqual(await ask(), [true]);
  for (const value of [true, false, 'yes', false, true]) h.send({ type: 'metered', value });
  assert.deepEqual(await ask(), [true, [false, false], [true, true]]);
  await h.stop();
});
