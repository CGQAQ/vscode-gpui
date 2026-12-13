import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function setup(t, mode) {
  const p = project(t);
  const file = join(p.dir, 'device-events');
  p.env = { DEVICE_LOG: file, DEVICE_CASE: mode };
  p.preload = './test/device-fixture/mock.mjs';
  const h = await launch(t, p, 'test/device-fixture');
  const events = () => existsSync(file) ? readFileSync(file, 'utf8').trim().split('\n') : [];
  async function modal(text, choice = 1) {
    const prompt = await h.next('modalMessage');
    assert.ok(prompt.text.includes(text), prompt.text);
    assert.doesNotMatch(prompt.detail, /private-|offline_access/);
    assert.ok(prompt.buttons[0].isCloseAffordance);
    if (choice !== null) h.result(prompt, choice);
    return prompt;
  }
  async function begin() {
    h.command('workbench.mcp.listServer');
    const server = await h.next('pick');
    assert.equal(server.items[0].label, 'Device fixture');
    h.result(server, 0);
    await modal('Start this MCP server once?');
  }
  async function review() {
    assert.match((await modal('Review device')).detail, /https:\/\/tools.invalid\/metadata/);
    assert.match((await modal('Check this sign-in')).detail, /https:\/\/id.invalid\/tenant.*tools.read/s);
  }
  async function client(value = 'example') {
    await modal('Choose a public');
    const input = await h.next('pick');
    assert.equal(input.title, 'Public device client ID');
    h.result(input, value);
  }
  async function code(choice = 2) {
    const prompt = await modal('Sign in on', choice);
    assert.match(prompt.detail, /https:\/\/id.invalid\/login.*SAMPLE-123/s);
  }
  async function results() {
    const list = await h.next('pick');
    assert.equal(list.items[1].label, 'device.authorized');
    assert.ok(events().includes('DELETE authenticated'));
    h.result(list, undefined, false);
  }
  async function stop() {
    assert.ok(!events().includes('unexpected'), events().join(', '));
    assert.doesNotMatch(await h.stop(), /private-|SAMPLE-123|offline_access|unhandled/i);
  }
  await begin();
  return { h, begin, modal, review, events, client, code, results, stop };
}

test('inspection acquires a public device session, waits for authorization and forgets it after DELETE', async t => {
  const f = await setup(t, 'pending');
  await f.review();
  await f.client();
  await f.code(1);
  const page = await f.h.next('openExternal');
  assert.equal(page.url, 'https://id.invalid/login');
  f.h.result(page, true);
  await f.modal('Complete device');
  const grant = await f.modal('Share account access', null);
  assert.match(grant.detail, /local.device.*tools.invalid\/mcp.*tools.read/s);
  assert.ok(!f.events().some(line => line.endsWith(' authenticated')));
  f.h.result(grant, 1);
  await f.results();
  assert.equal(f.events().filter(line => line === '/token').length, 2);
  await f.begin();
  await f.modal('Review device', 0);
  await f.stop();
});

test('invalid public client ID requires confirmation and replacement before another grant', async t => {
  const f = await setup(t, 'invalid-client');
  await f.review();
  await f.client();
  await f.modal('rejected this client');
  await f.client('second');
  await f.code();
  await f.modal('Share account access');
  await f.results();
  await f.stop();
});

test('registration uses a public device client without callback addresses and renews expired codes once', async t => {
  const f = await setup(t, 'renew');
  await f.review();
  await f.modal('Choose a public', 2);
  await f.code();
  await f.modal('code expired');
  await f.code();
  await f.modal('Share account access');
  await f.results();
  assert.equal(f.events().filter(e => e === '/register').length, 1);
  assert.equal(f.events().filter(e => e === '/device').length, 2);
  await f.stop();
});

test('discovery fails closed on wrong resource, issuer, origin, redirect, size or verification page', async t => {
  for (const name of ['cross-resource', 'resource', 'large', 'redirect', 'issuer', 'endpoint', 'page']) {
    await t.test(name, async t => {
      const f = await setup(t, name);
      if (name !== 'cross-resource') await f.modal('Review device');
      if (['issuer', 'endpoint', 'page'].includes(name)) await f.modal('Check this sign-in');
      if (name === 'page') await f.client();
      assert.match((await f.h.next('message')).text, /Could not inspect|authorization failed/);
      assert.equal(f.events()[0], 'initialize');
      if (name === 'cross-resource') assert.equal(f.events().length, 1);
      assert.ok(!f.events().includes('/token'));
      await f.stop();
    });
  }
});

test('broader scopes and denials never forward a token, a second 401 cannot restart consent', async t => {
  for (const name of ['scope', 'denied', 'refuse', 'reject-token']) {
    await t.test(name, async t => {
      const f = await setup(t, name);
      await f.review();
      await f.client();
      await f.code();
      if (name === 'reject-token' || name === 'refuse') await f.modal('Share account access', Number(name === 'reject-token'));
      if (name !== 'refuse') assert.match((await f.h.next('message')).text, /Could not inspect|authorization failed/);
      else {
        f.h.command('workbench.mcp.listServer');
        const again = await f.h.next('pick');
        assert.equal(again.title, 'MCP Servers');
        f.h.result(again, undefined, false);
      }
      assert.equal(f.events().filter(line => line.endsWith(' authenticated')).length, Number(name === 'reject-token'));
      assert.equal(f.events().filter(line => line === '/device').length, 1);
      await f.stop();
    });
  }
});

test('a code expiring while approval is open offers renewal without polling the expired grant', async t => {
  const f = await setup(t, 'short');
  await f.review();
  await f.client();
  const prompt = await f.modal('Sign in on', null);
  await delay(1100);
  f.h.result(prompt, 2);
  await f.modal('code expired');
  await f.code();
  await f.modal('Share account access');
  await f.results();
  assert.equal(f.events().filter(line => line === '/token').length, 1);
  await f.stop();
});

test('a later challenge cannot initiate discovery on an established session', async t => {
  const f = await setup(t, 'late');
  assert.match((await f.h.next('message')).text, /Could not inspect/);
  assert.ok(!f.events().includes('/metadata') && !f.h.pendingTypes().includes('modalMessage'));
  await f.stop();
});

test('closing or replacing the inspection cancels provider work and rejects late answers', async t => {
  const f = await setup(t, 'stall');
  await f.review();
  await f.client();
  await f.code();
  for (let n = 0; n < 100 && !f.events().includes('/token'); n++) await delay(25);
  assert.ok(f.events().includes('/token'));
  f.h.command('workbench.mcp.stopServer');
  for (let n = 0; n < 100 && !f.events().includes('aborted'); n++) await delay(10);
  assert.ok(f.events().includes('aborted'));
  await f.begin();
  await f.review();
  const old = await f.modal('Choose a public', null);
  f.h.command('device.dispose');
  f.h.result(old, 2);
  f.h.command('workbench.mcp.listServer');
  assert.match((await f.h.next('message')).text, /No extension MCP servers/);
  assert.ok(!f.events().includes('/register'));
  await f.stop();
});
