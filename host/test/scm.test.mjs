import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { project, launch } from './helpers.mjs';

test('SCM provider splices, command delegation, input and disposal through Code - OSS', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test/scm-fixture'));
  let handle;
  const send = (op, data) => h.send({ type: 'scm', op, handle, ...data });
  async function until(check) {
    for (;;) {
      const update = await h.next('scm');
      handle ??= update.handle;
      assert.equal(update.handle, handle);
      if (check(update.provider)) return update.provider;
    }
  }
  send('open');
  const repo = await until(r => r.groups.length);
  assert.equal(repo.label, 'Fixture SCM');
  assert.equal(repo.root, p.root);
  assert.equal(repo.count, 9);
  assert.equal(repo.groups.length, 1);
  const [group] = repo.groups;
  assert.deepEqual(group.resources.map(r => r.name), ['b', 'd', 'f', 'test.js']);
  assert.equal(group.resources[1].strike, true);
  assert.equal(group.resources[1].faded, true);
  assert.match(group.resources[1].tooltip, /Removed locally/);
  const click = index => send('resource', { group: group.handle, resource: group.resources[index].handle });
  send('select');
  click(1);
  assert.equal((await h.next('message')).text, 'Inspected d false');
  click(3);
  const diff = await h.next('diff');
  assert.equal(diff.title, 'Fixture diff');
  assert.equal(diff.before, 'source');
  h.result(diff);
  assert.equal(repo.input.placeholder, 'Describe your changes');
  assert.equal(repo.input.text, 'Draft');
  assert.equal(repo.accept, 'Submit');
  const data = { text: 'Commit\nbody', revision: repo.input.revision, commandVersion: repo.commandVersion };
  send('input', data);
  send('accept', data);
  assert.equal((await h.next('message')).text, 'Submitted Commit\nbody');
  const cleared = await until(r => r.input.text === '');
  assert.ok(cleared.input.revision > data.revision);
  send('input', data);
  send('accept', data);
  h.command('fixture.splice');
  const changed = await until(r => r.groups[0].resources[0]?.name === 'a');
  assert.equal(changed.input.enabled, false);
  assert.equal(changed.groups[0].label, 'Updated');
  assert.equal(changed.groups[1].label, 'Empty');
  assert.deepEqual(changed.groups[0].resources.map(r => r.name), ['a', 'b', 'e', 'f']);
  click(1); // Removed resources and stale input actions must not run.
  click(2);
  assert.equal((await h.next('message')).text, 'Inspected f false');
  h.command('fixture.hide');
  const hidden = await until(r => !r.input.visible);
  assert.equal(hidden.accept, undefined);
  assert.equal(hidden.groups.length, 1);
  h.command('fixture.dispose');
  await until(r => !r);
  await h.stop();
});
