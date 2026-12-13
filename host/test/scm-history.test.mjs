import assert from 'node:assert/strict';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function setup(t) {
  const h = await launch(t, project(t), 'test/scm-history-fixture');
  h.send({ type: 'scm', op: 'open' });
  let event;
  do { event = await h.next('scm'); }
  while (!event.provider?.hasHistoryProvider || !event.provider.hasArtifactProvider);
  const open = op => h.send({ type: 'scm', op, handle: event.handle });
  const pick = () => h.next('pick');
  const choose = (picker, label) => {
    const item = picker.items.find(i => i.label === label);
    assert.ok(item, label + ' not found in ' + JSON.stringify(picker.items));
    h.result(picker, item.handle);
  };
  const select = async label => choose(await pick(), label);
  const message = async () => (await h.next('message')).text;
  return { h, open, pick, choose, select, message };
}

test('history selects a revision, resolves its parent, opens a virtual diff and single-sided files', async t => {
  const { h, open, pick, choose, select } = await setup(t);
  for (const file of ['notes', 'deleted', 'added']) {
    open('history');
    const refs = await pick();
    assert.deepEqual(refs.items.map(i => i.label).slice(0, 3), ['main', 'origin/main', 'other']);
    assert.match(refs.items[0].description, /Current/);
    choose(refs, 'main');
    const items = await pick();
    assert.match(items.items[0].description, /cafe.*Ada/);
    choose(items, 'Improve notes');
    const changes = await pick();
    assert.match(changes.title, /Resolved notes/);
    choose(changes, file + '.txt');
    if (file === 'notes') {
      const diff = await h.next('diff');
      assert.equal(diff.before, 'old notes');
      assert.equal(diff.after, 'new notes');
      h.result(diff);
    } else {
      const doc = await h.next('virtualDocument');
      assert.equal(doc.text, file + ' notes');
      h.result(doc);
    }
  }
  open('history');
  await select('main');
  await select('Improve notes');
  await select('Compare with Parent');
  const merge = await pick();
  assert.equal(merge.items[0].label, 'merged.txt');
  h.result(merge, undefined, false);
  await h.stop();
});

test('history pages through refs and compares incoming and outgoing changes against a common ancestor', async t => {
  const { h, open, pick, choose, select } = await setup(t);
  open('history');
  await select('other');
  await select('Next Page');
  const more = await pick();
  assert.equal(more.items[0].label, 'Change 50');
  choose(more, 'Back');
  await select('Back');
  await select('Incoming Changes');
  const incoming = await pick();
  assert.equal(incoming.items[0].label, 'remote.txt');
  choose(incoming, 'Back');
  await select('Outgoing Changes');
  const outgoing = await pick();
  assert.equal(outgoing.items[0].label, 'head.txt');
  h.result(outgoing, undefined, false);
  await h.stop();
});

test('history ref deltas, selection changes and provider removal invalidate old picks', async t => {
  const { h, open, pick, choose } = await setup(t);
  open('history');
  const original = await pick();
  h.command('history.changeRef');
  assert.equal((await h.next('dismissPick')).requestId, original.requestId);
  choose(original, 'other');
  const changed = await pick();
  assert.match(changed.items[0].description, /Updated/);
  assert.ok(changed.items.some(i => i.label === 'v1'));
  assert.ok(!changed.items.some(i => i.label === 'other'));
  h.command('history.switchRef');
  assert.equal((await h.next('dismissPick')).requestId, changed.requestId);
  const switched = await pick();
  assert.equal(switched.items[0].label, 'other');
  assert.match(switched.items[0].description, /Current/);
  h.command('history.disable');
  assert.equal((await h.next('dismissPick')).requestId, switched.requestId);
  const { provider } = await h.next('scm');
  assert.equal(provider.hasHistoryProvider, false);
  assert.equal(provider.hasArtifactProvider, false);
  await h.stop();
});

test('artifact commands receive provider and artifact context or their original private arguments', async t => {
  const { h, open, pick, choose, select, message } = await setup(t);
  open('artifacts');
  await select('Builds');
  const items = await pick();
  assert.doesNotMatch(JSON.stringify(items), /history\.build|private-payload|arguments/);
  h.command('history.changeBuild');
  assert.equal((await h.next('dismissPick')).requestId, items.requestId);
  choose(items, 'Build 42');
  await select('Build 43');
  assert.equal(await message(), 'Opened Build 43');
  open('artifacts');
  await select('Builds');
  await select('release/');
  await select('artifact');
  assert.equal(await message(), 'Original arguments');
  await h.stop();
});

test('replacing an artifact provider cancels its in-flight work and repository disposal dismisses the picker', async t => {
  const { h, open, pick, select, message } = await setup(t);
  h.command('history.slow');
  assert.equal(await message(), 'Ready');
  open('artifacts');
  await select('Builds');
  assert.equal(await message(), 'Loading artifacts');
  h.command('history.replace');
  assert.equal(await message(), 'Cancelled artifacts');
  open('history');
  const refs = await pick();
  h.command('history.dispose');
  assert.equal((await h.next('dismissPick')).requestId, refs.requestId);
  h.result(refs, 0);
  await h.stop();
});

test('ref changes refresh immediately even while an extension ignores cancellation', async t => {
  const { h, open, pick, choose, message } = await setup(t);
  h.command('history.blockRefs');
  assert.equal(await message(), 'Ready');
  open('history');
  assert.equal(await message(), 'Loading refs');
  h.command('history.changeRef');
  const refreshed = await pick();
  assert.ok(refreshed.items.some(i => i.label === 'v1'));
  h.command('history.release');
  assert.equal(await message(), 'Released');
  choose(refreshed, 'main');
  const items = await pick();
  assert.equal(items.items[0].label, 'Improve notes');
  h.result(items, undefined, false);
  await h.stop();
});
