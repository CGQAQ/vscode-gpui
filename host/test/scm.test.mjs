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
  const click = (index, preserveFocus) =>
    send('resource', { group: group.handle, resource: group.resources[index].handle, preserveFocus });
  send('select');
  click(1);
  assert.equal((await h.next('message')).text, 'Inspected d false');
  click(1, true);
  assert.equal((await h.next('message')).text, 'Inspected d true');
  click(3, true);
  const beside = await h.next('diff');
  assert.equal(beside.preserveFocus, true);
  h.result(beside);
  click(3);
  const diff = await h.next('diff');
  assert.equal(diff.preserveFocus, false);
  assert.equal(diff.column, beside.column);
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

test('SCM menus forward original objects and revalidate conditions before executing', async t => {
  const h = await launch(t, project(t), resolve('test/scm-fixture'));
  h.send({ type: 'scm', op: 'open' });
  let update;
  do { update = await h.next('scm'); } while (!update.provider.groups.length);
  const { handle, provider: { groups, actions } } = update;
  const group = groups[0];
  const [b, d, , diff] = group.resources;
  const menu = (command, target, row) => h.send({ type: 'scm', op: 'menu', handle,
    command: 'fixture.' + command, group: target?.handle, resource: row?.handle });
  assert.deepEqual(actions[0].map(i => i.id), ['fixture.repoAction']);
  assert.equal(actions[group.menu][0].id, 'fixture.groupAction');
  assert.ok(actions[group.menu][0].icon);
  assert.equal(b.menu, d.menu);
  assert.equal(actions[d.menu][0].id, 'fixture.rowAction');
  assert.ok(actions[d.menu][0].enabled);
  assert.equal(actions[d.menu][1].children[0].id, 'fixture.nestedAction');
  assert.deepEqual(actions[diff.menu], []);
  menu('repoAction');
  assert.equal((await h.next('message')).text, 'SCM provider fixture');
  menu('groupAction', group);
  assert.equal((await h.next('message')).text, 'SCM group changes');
  menu('rowAction', group, diff); // Wrong context.
  menu('rowAction', group, d);
  assert.equal((await h.next('message')).text, 'SCM resource d');
  menu('nestedAction', group, b);
  assert.equal((await h.next('message')).text, 'SCM resource b');
  h.command('fixture.lock');
  const locked = await h.next('scmMenus');
  assert.equal(locked.handle, handle);
  assert.equal(locked.actions[d.menu].length, 1);
  assert.equal(locked.actions[d.menu][0].enabled, 0);
  menu('rowAction', group, d);
  menu('nestedAction', group, b);
  menu('repoAction', group, d);
  menu('groupAction', group);
  assert.equal((await h.next('message')).text, 'SCM group changes');
  await h.stop();
});

test('SCM validation follows UTF-16 cursor moves, explicit messages and provider lifetime', async t => {
  const h = await launch(t, project(t), resolve('test/scm-fixture'));
  h.send({ type: 'scm', op: 'open' });
  let event;
  do { event = await h.next('scm'); } while (!event.provider.groups.length);
  const { handle, provider: { input: { revision } } } = event;
  const input = (text, cursor) => h.send({ type: 'scm', op: 'input', handle, revision, text, cursor });
  const next = async () => {
    const e = await h.next('scmValidation');
    assert.equal(e.handle, handle);
    assert.equal(e.revision, revision);
    return e.validation;
  };
  input('late', 4);
  h.command('fixture.validate');
  assert.equal((await h.next('message')).text, 'Waiting for validation');
  input('🐈a', 2);
  assert.deepEqual(await next(), { message: '🐈a at 2', severity: 2 });
  h.command('fixture.finishValidation');
  input('🐈a', 3);
  assert.equal(await next(), undefined);
  assert.deepEqual(await next(), { message: '🐈a at 3', severity: 2 });
  h.command('fixture.notice');
  assert.deepEqual(await next(), { message: 'Check this change', severity: 1 });
  h.command('fixture.clearValidation');
  assert.equal(await next(), undefined);
  h.command('fixture.dispose');
  while ((await h.next('scm')).provider) { /* wait for removal */ }
  assert.ok(!h.pendingTypes().includes('scmValidation'));
  await h.stop();
});
