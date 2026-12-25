import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function open(t, extra) {
  const p = project(t);
  const h = await launch(t, p, 'test/timeline-menus-fixture', ...(extra ? [extra(p)] : []));
  const send = (op, fields = {}) => h.send({ type: 'timeline', id: 1, op, ...fields });
  async function next(count = 4) {
    for (;;) {
      const value = await h.next('timeline');
      if (!value.loading && value.items.length === count) return value;
    }
  }
  const menu = async () => (await h.next('timelineMenus')).menus;
  const change = async (selection, fields) => {
    send('context', { selection, ...fields });
    return menu();
  };
  const act = (menus, command, key, id = 1) =>
    h.send({ type: 'timelineMenuCommand', id, token: menus.token, key, command });
  send('observe', { path: p.path });
  const first = await next();
  return { h, send, next, menu, change, act, first, keys: first.items.map(row => row.key) };
}

const items = (table, key) => table.tables[key == null ? 0 : table.rows[key]];
const ids = (table, key) => items(table, key).map(e => e.id);

test('Timeline menus scope title, inline, nested and disabled actions and preserve the provider object', async t => {
  const { h, send, menu, change, act, first: { menus }, keys: [one, two, note] } = await open(t);
  assert.deepEqual(ids(menus), ['clock.title']);
  assert.deepEqual(ids(menus, one), ['clock.inspect', 'clock.single']);
  assert.equal(items(menus, one)[0].iconId, 'search');
  assert.equal(menus.rows[one], menus.rows[two]);
  assert.deepEqual(items(menus, note), []);
  act(menus, 'clock.title');
  assert.deepEqual(await h.message(), ['title', true, 'file', false]);
  act(menus, 'clock.inspect', note);
  act(menus, 'clock.title', one);
  act(menus, 'clock.inspect', one);
  assert.deepEqual(await h.message(), ['inspect', 'one', true, true, 'clock', 'file', 'single', 1]);
  const updated = await change([], { focused: true, pinned: true });
  assert.deepEqual(ids(updated), ['clock.title', 'clock.pinned']);
  assert.deepEqual(items(updated, note)[0].children.map(c => c.id), ['clock.info']);
  act(updated, 'clock.info', note);
  assert.equal((await h.message())[1], 'three');
  h.command('clock.lock');
  const locked = await menu();
  assert.equal(items(locked, one)[0].enabled, 0);
  act(locked, 'clock.inspect', one);
  act(updated, 'clock.single', one);
  send('open', { action: one });
  assert.equal(await h.message(), 'opened row');
  await h.stop();
});

test('selection contexts depend on membership and arguments stay within the clicked provider', async t => {
  const { h, change, act, keys: [one, two, note, four] } = await open(t);
  const pair = await change([one, two]);
  assert.deepEqual(ids(pair, one), ['clock.compare', 'clock.selection']);
  assert.deepEqual(ids(pair, four), ['clock.inspect', 'clock.single']);
  act(pair, 'clock.selection', two);
  assert.deepEqual(await h.message(), ['selection', 'two', true, true, 'clock', 'file', ['one', 'two'], 1]);
  act(pair, 'clock.single', four);
  assert.equal((await h.message())[6], 'single');
  const mixed = await change([one, note]);
  assert.deepEqual(ids(mixed, one), ['clock.selection']);
  // The other one is a commit or an entry of local history.
  assert.deepEqual(ids(await change([one, null]), one), ['clock.compare', 'clock.selection']);
  const all = await change([one, four, two]);
  act(pair, 'clock.selection', one);
  act(all, 'clock.selection', four);
  assert.deepEqual((await h.message())[6], ['four']);
  act(all, 'clock.selection', one);
  assert.deepEqual((await h.message())[6], ['one', 'two']);
  await h.stop();
});

test('a workspace timeline has no URI and cannot reuse file actions', async t => {
  const { h, send, next, act, first } = await open(t);
  send('observe', { id: 2, forWorkspace: true });
  const { items, menus, workspace } = await next(1);
  assert.equal(workspace, true);
  assert.deepEqual(ids(menus), ['clock.workspace', 'clock.pinned']);
  act(first.menus, 'clock.title', undefined, 2);
  act(menus, 'clock.workspace', undefined, 2);
  assert.deepEqual(await h.message(), ['workspace', false, null, true]);
  act(menus, 'clock.inspect', items[0].key, 2);
  assert.deepEqual((await h.message()).slice(0, 7), ['inspect', 'all', true, true, 'clock', null, 'single']);
  await h.stop();
});

test('cancellation, reused handles and disposal cannot redirect stale commands', async t => {
  const { h, next, first, act } = await open(t);
  h.command('clock.delay');
  assert.equal(await h.message(), 'waiting');
  h.command('clock.reload');
  const fresh = await next();
  h.command('clock.release');
  assert.equal(await h.message(), 'released');
  act(first.menus, 'clock.inspect', first.items[0].key);
  act(fresh.menus, 'clock.inspect', fresh.items[0].key);
  assert.equal((await h.message())[7], 3);
  h.command('clock.dispose');
  await next(1);
  act(fresh.menus, 'clock.inspect', fresh.items[0].key);
  h.command('clock.done');
  assert.equal(await h.message(), 'done');
  await h.stop();
});

test('a second extension gets a read-only copy and command activation rechecks context', async t => {
  const { h, act, first, menu } = await open(t, p => {
    writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
      name: 'lazy-timeline', publisher: 'gpui', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: './lazy.cjs',
      contributes: {
        commands: [{ command: 'other.inspect', title: 'Inspect' }, { command: 'other.hide', title: 'Hide' }],
        menus: { 'timeline/item/context': [{ command: 'other.inspect' }, { command: 'other.hide', when: '!other.hidden' }] },
      },
    }));
    writeFileSync(join(p.dir, 'lazy.cjs'), `
      const v = require('vscode');
      exports.activate = async () => {
        v.commands.registerCommand('other.hide', () => v.window.showInformationMessage('"unexpected"'));
        v.commands.registerCommand('other.inspect', item => v.window.showInformationMessage(JSON.stringify(
          [Object.isFrozen(item), item.id, 'secret' in item, !!item.command])));
        await v.commands.executeCommand('setContext', 'other.hidden', true);
      };
    `);
    return p.dir;
  });
  act(first.menus, 'other.hide', first.items[0].key);
  const updated = await menu();
  act(updated, 'other.inspect', first.items[0].key);
  assert.deepEqual(await h.message(), [true, 'one', false, false]);
  await h.stop();
});
