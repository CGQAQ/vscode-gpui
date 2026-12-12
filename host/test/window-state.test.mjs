import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { project, launch } from './helpers.mjs';

test('window focus and user activity are independent and suppress duplicate notifications', async t => {
  const p = project(t);
  p.env = { CODE_GPUI_WINDOW_FOCUSED: '0', CODE_GPUI_WINDOW_ACTIVE: '0' };
  const h = await launch(t, p, resolve('test/window-state-fixture'));
  const state = change => h.send({ type: 'windowState', ...change });
  h.command('state.read');
  assert.deepEqual(await h.message(), ['read', false, false]);
  state({ active: false });
  state({ focused: true });
  assert.deepEqual(await h.message(), ['change', true, false]);
  state({ focused: true });
  state({ active: true });
  assert.deepEqual(await h.message(), ['change', true, true]);
  state({ active: true, focused: false });
  assert.deepEqual(await h.message(), ['change', false, true]);
  state({ focused: 'true', active: null });
  state({ active: false });
  assert.deepEqual(await h.message(), ['change', false, false]);
  h.command('state.read');
  assert.deepEqual(await h.message(), ['read', false, false]);
  await h.stop();
});
