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
