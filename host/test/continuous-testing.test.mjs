import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { project, launch } from './helpers.mjs';

async function fixture(t) {
  const p = project(t);
  const h = await launch(t, p, resolve('test/testing-fixture'));
  const send = (op, id) => h.send({ type: 'testing', op, id });
  const find = (s, label) => s.items.find(i => i.label === label);
  async function until(matches) {
    for (;;) {
      const { snapshot } = await h.next('testing');
      if (matches(snapshot)) return snapshot;
    }
  }
  let version = 0;
  const edit = text => h.send({ type: 'document', path: p.path, version: ++version,
    languageId: 'javascript', text, active: true, dirty: true });
  edit('original');
  send('open');
  const initial = await until(s => s.canWatch && find(s, 'Suite'));
  assert.equal(initial.watching, false);
  const suite = find(initial, 'Suite').id;
  send('toggle', suite);
  const tree = await until(s => find(s, 'Passing'));
  return { h, send, edit, find, until, suite, ok: find(tree, 'Passing').id, fail: find(tree, 'Failing').id };
}

test('continuous profiles create successive detached runs on edits and stop separately from cancellation', async t => {
  const { h, send, edit, find, until } = await fixture(t);
  h.command('testing.startContinuousRun');
  const first = await until(s => s.watching && !s.running && s.output.includes('Continuous Suite #1'));
  assert.equal(first.items[0].watch, 'active');
  assert.equal(find(first, 'Suite').watch, 'inherited');
  assert.equal(find(first, 'Suite').state, 'passed');
  edit('fail');
  const failed = await until(s => s.watching && !s.running && s.output.includes('Changed input failed'));
  assert.equal(find(failed, 'Suite').state, 'failed');
  edit('hold');
  await until(s => s.running && s.watching && s.output.includes('Continuous Suite #3'));
  send('cancel');
  await until(s => !s.running && s.watching && s.output.includes('Current run cancelled'));
  edit('restored');
  await until(s => !s.running && s.watching && s.output.includes('Continuous Suite #4'));
  edit('hold');
  await until(s => s.running && s.watching);
  h.command('testing.stopContinuousRun');
  const end = await until(s => !s.running && !s.watching && s.output.includes('Current run cancelled'));
  assert.equal(find(end, 'Suite').watch, 'available');
  assert.equal((await h.next('message')).text, 'Stopped watching Suite');
  await h.stop();
});

test('extension API registers exact test scopes and removes descendants and disabled profiles', async t => {
  const { h, send, find, until, fail } = await fixture(t);
  h.command('fixture.startWatch');
  const watched = await until(s => s.watching && s.output.includes('Continuous Passing #1'));
  assert.equal(find(watched, 'Passing').watch, 'active');
  assert.equal(find(watched, 'Failing').watch, 'available');
  send('watch', fail);
  await until(s => find(s, 'Failing').watch === 'active');
  h.command('fixture.stopWatch');
  await until(s => !s.watching);
  const stops = [(await h.next('message')).text, (await h.next('message')).text];
  assert.deepEqual(stops.sort(), ['Stopped watching Failing', 'Stopped watching Passing']);
  h.command('fixture.startWatch');
  await until(s => s.watching);
  h.command('fixture.disableWatch');
  await until(s => !s.watching && !s.canWatch);
  assert.equal((await h.next('message')).text, 'Stopped watching Passing');
  await h.stop();
});

test('continuous run picker filters tags, accepts multiple profiles, and surfaces startup failures', async t => {
  const { h, send, find, until, ok, fail } = await fixture(t);
  h.command('fixture.moreProfiles');
  // Wait for the extension host to publish the tag and profile changes.
  await until(s => find(s, 'Passing')?.watch === 'available');
  send('watchUsing', fail);
  await until(s => s.watching && find(s, 'Failing').watch === 'active');
  send('unwatch', fail);
  await until(s => !s.watching);
  send('watchUsing', ok);
  const pick = await h.next('pick');
  assert.equal(pick.canPickMany, true);
  assert.deepEqual(pick.items.map(i => i.label), ['Run', 'Tagged Debug']);
  h.result(pick, [0, 1]);
  await until(s => s.watching && s.output.includes('Watch failed to start'));
  send('unwatch');
  await until(s => !s.watching);
  await h.stop();
});
