import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const privateData = /private-|EXAMPLE|eyJhbG|offline_access/;
const config = 'mcp.enterpriseManagedAuth.idp';
const profile = { issuer: 'https://login.invalid/org', clientId: 'organization' };

async function setup(t, mode) {
  const p = project(t);
  const file = join(p.dir, 'events');
  p.env = { DEVICE_LOG: file, DEVICE_CASE: mode };
  p.preload = './test/enterprise-fixture/mock.mjs';
  const user = join(p.dir, 'state');
  mkdirSync(user);
  const settings = next => writeFileSync(join(user, 'settings.json'), JSON.stringify({ [config]: next }));
  if (mode.startsWith('root')) settings({ ...profile, issuer: 'https://login.invalid' });
  else if (mode === 'invalid-profile-url') settings({ ...profile, issuer: 'http://login.invalid' });
  else if (mode === 'invalid-profile-id') settings({ ...profile, clientId: 'invalid client' });
  else if (mode !== 'workspace') settings(profile);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify({ [config]: { ...profile, issuer: 'https://workspace.invalid' } }));
  const h = await launch(t, p, 'test/device-fixture');
  const events = () => existsSync(file) ? readFileSync(file, 'utf8').trim().split('\n') : [];
  async function modal(text, choice = 1) {
    const prompt = await h.next('modalMessage');
    assert.ok(prompt.text.includes(text), prompt.text);
    assert.doesNotMatch(prompt.detail, /private-|eyJhbG|offline_access|workspace.invalid/);
    assert.ok(prompt.buttons[0].isCloseAffordance);
    if (choice !== null) h.result(prompt, choice);
    return prompt;
  }
  async function begin() {
    h.command('workbench.mcp.listServer');
    h.result(await h.next('pick'), 0);
    await modal('Start this MCP server once?');
    await modal('Review device');
  }
  async function login() {
    await modal('Choose device', 2);
    await modal('Check enterprise');
    const confirm = await modal('Start enterprise');
    assert.match(confirm.detail, /tools.invalid.*id.invalid.*tools.read.*login.invalid.*organization/s);
    await modal('Sign in on', 2);
  }
  async function stop() {
    assert.ok(!events().includes('unexpected'), events().join(', '));
    assert.doesNotMatch(await h.stop(), privateData);
    for (const item of readdirSync(user, { recursive: true, withFileTypes: true })) {
      if (item.isFile()) assert.doesNotMatch(readFileSync(join(item.parentPath, item.name), 'utf8'), privateData);
    }
  }
  await begin();
  return { h, begin, login, modal, events, settings, stop };
}

test('XAA device login verifies its signed assertion and obtains a separate public-client resource session', async t => {
  const f = await setup(t, 'root');
  await f.login();
  await f.modal('Request access');
  const client = await f.modal('Approve this resource client');
  assert.match(client.detail, /https:\/\/id.invalid\/redeem.*tool-client/s);
  assert.equal(client.buttons[1].label, 'Use Public Client');
  const share = await f.modal('Share account', null);
  assert.ok(!f.events().some(line => line.endsWith(' authenticated')));
  f.h.result(share, 1);
  const result = await f.h.next('pick');
  assert.equal(result.items[1].label, 'device.authorized');
  assert.ok(f.events().includes('DELETE authenticated'));
  f.h.result(result, undefined, false);
  await f.begin();
  await f.modal('Choose device', 0);
  assert.equal(f.events().filter(e => e === 'sign in').length, 1);
  await f.stop();
});

test('workspace settings cannot select the enterprise identity provider', async t => {
  const f = await setup(t, 'workspace');
  await f.modal('Check this sign-in provider', 0);
  assert.ok(!f.events().includes('login discovery'));
  await f.stop();
});

test('invalid enterprise endpoints, signatures, client IDs and grants fail without sharing a token', async t => {
  for (const mode of ['endpoint', 'keys', 'root-discovery', 'root-claim', 'id', 'forged', 'audience', 'jag-resource', 'jag-scope', 'client', 'scope']) {
    await t.test(mode, async t => {
      const f = await setup(t, mode);
      if (['endpoint', 'keys', 'root-discovery'].includes(mode)) {
        await f.modal('Choose device', 2);
        await f.modal('Check enterprise');
      } else {
        await f.login();
        if (!['id', 'root-claim'].includes(mode)) await f.modal('Request access');
        if (mode === 'scope') await f.modal('Approve this resource');
      }
      assert.match((await f.h.next('message')).text, /authorization failed|Could not inspect/);
      assert.equal(f.events().includes('redeem'), mode === 'scope');
      assert.ok(!f.events().some(line => line.endsWith(' authenticated')));
      await f.stop();
    });
  }
});

test('cancelling a resource client prompt is distinct from approving a public client', async t => {
  for (const step of ['cancel', 'masked']) await t.test(step, async t => {
    const f = await setup(t, step);
    await f.login();
    await f.modal('Request access');
    await f.modal('Approve this resource', step === 'masked' ? 2 : 0);
    if (step === 'masked') {
      const input = await f.h.next('pick');
      assert.equal(input.options.password, true);
      assert.match(input.options.prompt, /https:\/\/id.invalid\/redeem/);
      f.h.result(input, undefined, false);
    }
    await f.begin();
    await f.modal('Choose device', 0);
    assert.ok(!f.events().includes('redeem'));
    await f.stop();
  });
});

test('revoking the issuer or disposing the server during resource approval invalidates the grant', async t => {
  for (const reason of ['issuer', 'invalid-profile', 'dispose']) await t.test(reason, async t => {
    const f = await setup(t, reason);
    await f.login();
    await f.modal('Request access');
    const approval = await f.modal('Approve this resource', null);
    if (reason === 'issuer') f.settings({ ...profile, clientId: 'replacement' });
    else if (reason === 'invalid-profile') f.settings({ ...profile, issuer: 'broken' });
    else f.h.command('device.dispose');
    const timeout = Date.now() + 4000;
    let stopped = false;
    while (!stopped && Date.now() < timeout) {
      const state = await f.h.next('progress');
      stopped = state.done && state.title?.startsWith('Inspecting');
    }
    assert.ok(stopped);
    f.h.result(approval, 1);
    assert.ok(!f.events().includes('redeem'));
    await f.stop();
  });
});

test('cancelling an in-flight resource redemption aborts I/O and unregisters the enterprise provider', async t => {
  const f = await setup(t, 'stall');
  await f.login();
  await f.modal('Request access');
  await f.modal('Approve this resource');
  for (let n = 0; n < 120 && !f.events().includes('redeem'); n++) await delay(25);
  assert.ok(f.events().includes('redeem'));
  f.h.command('workbench.mcp.stopServer');
  for (let n = 0; n < 100 && !f.events().includes('aborted'); n++) await delay(25);
  assert.ok(f.events().includes('aborted'));
  await f.begin();
  await f.modal('Choose device', 0);
  await f.stop();
});

test('an invalid optional enterprise profile leaves ordinary public device sign-in available', async t => {
  for (const mode of ['invalid-profile-url', 'invalid-profile-id']) await t.test(mode, async t => {
    const f = await setup(t, mode);
    await f.modal('Check this sign-in provider');
    await f.modal('Choose a public');
    f.h.result(await f.h.next('pick'), 'example');
    await f.modal('Sign in on', 2);
    await f.modal('Share account');
    const result = await f.h.next('pick');
    assert.equal(result.items[1].label, 'device.authorized');
    f.h.result(result, undefined, false);
    await f.stop();
  });
});

test('a synthetic confidential client requires separate approval and rejects an echoed secret', async t => {
  for (const mode of ['confidential', 'echo']) await t.test(mode, async t => {
    const f = await setup(t, mode);
    await f.login();
    await f.modal('Request access');
    const client = await f.modal('Approve this resource', 2);
    assert.deepEqual(client.buttons.map(b => b.label), ['Cancel', 'Enter One-Time Secret']);
    const input = await f.h.next('pick');
    assert.equal(input.options.password, true);
    assert.match(input.options.prompt, /https:\/\/id.invalid\/redeem/);
    f.h.result(input, 'private-synthetic-value');
    const approval = await f.modal('Send the resource secret once?', null);
    assert.ok(!f.events().includes('redeem'));
    f.h.result(approval, 1);
    if (mode === 'echo') {
      assert.match((await f.h.next('message')).text, /authorization failed/);
      assert.ok(!f.events().some(line => line.endsWith(' authenticated')));
    } else {
      await f.modal('Share account');
      const result = await f.h.next('pick');
      assert.equal(result.items[1].label, 'device.authorized');
      f.h.result(result, undefined, false);
    }
    assert.equal(f.events().filter(line => line === 'redeem').length, 1);
    await f.stop();
  });
});
