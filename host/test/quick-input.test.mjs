import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

async function start(t) {
  return launch(t, project(t), resolve('test/quick-input-fixture'));
}

test('showInputBox preserves defaults and rejects obsolete validation replies', async t => {
  const h = await start(t);
  h.command('quick.testInput');
  const pick = await h.next('pick');
  assert.equal(pick.initialValue, '🌍old');
  assert.equal(pick.title, 'Create a branch');
  assert.equal(pick.placeholder, 'Name');
  assert.equal(pick.options.prompt, 'Choose a short name.');
  assert.deepEqual(pick.options.selection, [2, 5]);
  assert.equal(pick.options.ignoreFocusOut, true);
  const id = pick.options.validator;
  const check = (revision, value) => h.send({ type: 'validateInput', id, revision, value });
  check(1, 'slow');
  check(2, '');
  assert.deepEqual(await h.next('inputValidated'), {
    type: 'inputValidated', id, revision: 2, validation: { message: 'Required', severity: 3 },
  });
  check(1, 'throw');
  await new Promise(resolve => setTimeout(resolve, 200));
  check(3, 'throw');
  assert.deepEqual((await h.next('inputValidated')).validation, { message: 'Unable to validate this input.', severity: 3 });
  check(4, 'warn');
  assert.deepEqual((await h.next('inputValidated')).validation, { message: 'Check spelling', severity: 2 });
  h.result(pick, 'warn');
  assert.deepEqual(await h.message(), ['warn', 4]);
  await h.stop();
});

test('validation stays bound to the current request and cancellation ends it', async t => {
  const h = await start(t);
  h.command('quick.testInput');
  const first = await h.next('pick');
  h.command('quick.cancel');
  assert.equal((await h.next('dismissPick')).requestId, first.requestId);
  assert.deepEqual(await h.message(), [null, 0]);
  h.command('quick.testInput');
  const second = await h.next('pick');
  h.send({ type: 'validateInput', id: first.options.validator, revision: 1, value: 'old' });
  h.send({ type: 'validateInput', id: second.options.validator, revision: 1, value: 'valid' });
  assert.deepEqual(await h.next('inputValidated'), { type: 'inputValidated', id: second.options.validator, revision: 1 });
  h.result(second, 'valid');
  assert.deepEqual(await h.message(), ['valid', 1]);
  h.command('quick.testMasked');
  const secret = await h.next('pick');
  assert.equal(secret.options.password, true);
  h.result(secret, 'masked-test');
  assert.equal(await h.message(), 'received 11');
  assert.doesNotMatch(await h.stop(), /masked-test/);
});

function event(h, pick, action, data) {
  h.send({ type: 'quickInput', ...pick.options.live, action, ...data });
}

test('live picks preserve original buttons and reject stale handles after replacement', async t => {
  const h = await start(t);
  h.command('quick.testLivePick');
  const first = await h.next('pick');
  assert.equal(first.title, 'Pick a project · 1 of 2');
  assert.equal(first.options.live.opening, true);
  assert.equal(first.options.active, 2);
  assert.equal(first.options.matchDetail, true);
  assert.deepEqual(first.items.map(item => item.handle), [0, 2, 3]);
  assert.equal(first.items[0].picked, true);
  assert.equal(first.items[1].group, 'More');
  assert.equal(first.items[1].buttons[0].tooltip, 'Remove');
  assert.equal(first.items[2].alwaysShow, true);
  event(h, first, 'button', { handle: -1 });
  assert.equal(await h.message(), 'back');
  event(h, first, 'button', { item: 2, handle: 0 });
  assert.deepEqual(await h.message(), [true, 'Beta', true]);
  event(h, first, 'active', { value: [1] });
  event(h, first, 'active', { value: [0] });
  assert.deepEqual(await h.message(), ['active', 'Alpha']);
  event(h, first, 'button', { handle: 1 });
  const next = await h.next('pick');
  assert.equal(next.options.live.session, first.options.live.session);
  assert.ok(next.options.live.revision > first.options.live.revision);
  assert.equal(next.options.live.opening, false);
  assert.equal(next.initialValue, undefined);
  event(h, first, 'button', { item: 2, handle: 0 });
  event(h, first, 'accept');
  event(h, next, 'button', { item: 2, handle: 0 });
  assert.deepEqual(await h.message(), [false, 'Gamma', true]);
  event(h, next, 'selection', { value: [0, 2] });
  event(h, next, 'accept');
  assert.deepEqual(await h.message(), ['selected', 'Alpha', 'Gamma']);
  assert.equal(await h.message(), 'accepted Alpha,Gamma');
  assert.equal((await h.next('closeQuickInput')).session, next.options.live.session);
  assert.equal(await h.message(), 'picker hidden');
  await h.stop();
});

test('createInputBox supports correction, multiple steps and new sessions on reshow', async t => {
  const h = await start(t);
  h.command('quick.testLiveBox');
  const first = await h.next('pick');
  assert.equal(first.options.validation.severity, 3);
  assert.deepEqual(first.options.selection, [0, 3]);
  event(h, first, 'accept');
  event(h, first, 'value', { value: 'x' });
  const valid = await h.next('pick');
  assert.equal(valid.options.validation, undefined);
  assert.equal(valid.initialValue, undefined);
  event(h, valid, 'accept');
  assert.equal(await h.message(), 'submitted x');
  const step = await h.next('pick');
  assert.equal(step.initialValue, 'next');
  assert.deepEqual(step.options.selection, [2, 4]);
  event(h, step, 'accept');
  assert.equal(await h.message(), 'submitted next');
  assert.equal((await h.next('closeQuickInput')).session, first.options.live.session);
  assert.equal(await h.message(), 'box hidden');
  const again = await h.next('pick');
  assert.notEqual(again.options.live.session, first.options.live.session);
  event(h, first, 'accept');
  event(h, again, 'hide');
  assert.equal(await h.message(), 'box hidden');
  await h.stop();
});

test('showQuickPick previews the original focused object once per change', async t => {
  const h = await start(t);
  h.command('quick.testPreview');
  const pick = await h.next('pick');
  const id = pick.options.focusId;
  for (const handle of [0, 0, 5, 1]) h.send({ type: 'focusPick', id, handle });
  assert.deepEqual(await h.message(), ['preview', 0]);
  assert.deepEqual(await h.message(), ['preview', 1]);
  h.result(pick, 1);
  assert.deepEqual(await h.message(), ['picked', 1]);
  await h.stop();
});
