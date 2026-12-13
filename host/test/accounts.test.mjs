import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

function fixture(dir, name, contributes, source) {
  const root = join(dir, name);
  mkdirSync(root);
  writeFileSync(join(root, 'package.json'), JSON.stringify({
    name, version: '1.0.0', publisher: 'local', engines: { vscode: '^1.90.0' }, main: './test.cjs', contributes,
  }));
  writeFileSync(join(root, 'test.cjs'), "const v = require('vscode'); exports.activate = context => {" + source + "}");
  return root;
}

test('accounts activate on demand, prompt before sharing and remember explicit consent', async t => {
  const p = project(t);
  const provider = fixture(p.dir, 'provider', { authentication: [{ id: 'test', label: 'Local' }] }, `
    const changes = new v.EventEmitter();
    const sessions = [];
    context.subscriptions.push(v.authentication.registerAuthenticationProvider('test', 'Local', {
      onDidChangeSessions: changes.event,
      getSessions() { return sessions; },
      createSession(scopes) {
        const session = { id: 's', scopes, accessToken: 'dummy', account: { id: '1', label: 'Sam' } };
        sessions.push(session);
        changes.fire({ added: [session], changed: [], removed: [] });
        return session;
      },
      removeSession() {}
    }));
  `);
  const consumer = fixture(p.dir, 'client', { commands: [{ command: 'test.session', title: 'Sign in' }] }, `
    v.commands.registerCommand('test.session', async () => {
      const read = opts => v.authentication.getSession('test', ['email'], opts);
      const before = await read({ silent: true });
      const first = await read({ createIfNone: true }).catch(() => null);
      const after = await read({ silent: true });
      const accounts = await v.authentication.getAccounts('test');
      return v.window.showInformationMessage(JSON.stringify([
        !!before, !!first, after?.accessToken === 'dummy', accounts.map(a => a.label)
      ]));
    });
  `);
  const h = await launch(t, p, provider, consumer);
  for (const allow of [false, true]) {
    h.command('test.session');
    const req = await h.next('consent');
    assert.equal(req.extension, 'local.client');
    assert.deepEqual(req.scopes, ['email']);
    assert.doesNotMatch(JSON.stringify(req), /dummy/);
    h.result(req, undefined, allow);
    assert.deepEqual(await h.message(), [false, allow, allow, allow ? ['Sam'] : []]);
  }
  await h.stop();
});

test('secret store APIs use the native bridge and report changes, including failure handling', async t => {
  const p = project(t);
  const client = fixture(p.dir, 'client', { commands: [{ command: 'test.secrets', title: 'Store' }] }, `
    v.commands.registerCommand('test.secrets', async () => {
      const s = context.secrets;
      const changes = [];
      s.onDidChange(e => changes.push(e.key));
      await s.store('key', 'dummy');
      const value = await s.get('key');
      const keys = await s.keys();
      await s.delete('key');
      const failed = await s.store('failed', '').then(() => false, () => true);
      return v.window.showInformationMessage(JSON.stringify([value === 'dummy', keys, changes, failed]));
    });
  `);
  const h = await launch(t, p, client);
  h.command('test.secrets');
  for (const [action, value, ok] of [['store'], ['get', 'dummy'], ['keys', ['key']], ['delete'], ['store', null, false]]) {
    const req = await h.next('secret');
    assert.equal(req.extension, 'local.client');
    assert.equal(req.operation.action, action);
    h.result(req, value, ok);
  }
  assert.deepEqual(await h.message(), [true, ['key'], ['key', 'key'], true]);
  await h.stop();
});

async function accounts(t) {
  const p = project(t);
  const commands = (prefix, names) => names.split(' ').map(name => ({ command: prefix + '.' + name, title: name }));
  const provider = fixture(p.dir, 'provider', {
    authentication: [{ id: 'test', label: 'Local' }],
    commands: commands('provider', 'status expire restore dispose register fail widen'),
  }, `
    const changes = new v.EventEmitter(), removed = [];
    const session = (id, label, scopes) => ({
      id, account: { id: 'id-' + label, label }, scopes, accessToken: 'private-token-' + id,
    });
    const alice = [session('one', 'Alice', ['email']), session('two', 'Alice', ['profile'])];
    let sessions = [...alice, session('three', 'Bob', ['profile'])];
    let registration, sequence = 0, fail = false;
    function register() {
      registration = v.authentication.registerAuthenticationProvider('test', 'Local', {
        onDidChangeSessions: changes.event,
        getSessions(scopes) { return sessions.filter(s => !scopes || scopes.every(scope => s.scopes.includes(scope))); },
        createSession(scopes) {
          const result = session('extra-' + sequence++, 'Created', [...scopes, 'admin']);
          sessions.push(result);
          changes.fire({ added: [result], changed: [], removed: [] });
          return result;
        },
        removeSession(id) {
          if (fail) throw new Error('private-token-' + id);
          const expired = sessions.filter(s => s.id === id);
          sessions = sessions.filter(s => s.id !== id);
          removed.push(id);
          changes.fire({ added: [], changed: [], removed: expired });
        },
      }, { supportsMultipleAccounts: true });
      context.subscriptions.push(registration);
    }
    register();
    const command = (id, handler) => v.commands.registerCommand('provider.' + id, handler);
    command('status', () => v.window.showInformationMessage(JSON.stringify({ removed, active: sessions.map(s => s.id) })));
    command('expire', () => {
      sessions = sessions.filter(s => s.account.label !== 'Alice');
      changes.fire({ added: [], changed: [], removed: alice });
    });
    command('restore', () => {
      sessions.push(...alice);
      changes.fire({ added: alice, changed: [], removed: [] });
    });
    command('dispose', () => registration.dispose());
    command('register', register);
    command('fail', () => { fail = true; });
    command('widen', () => {
      sessions = sessions.map(s => s.id === 'one' ? { ...s, scopes: [...s.scopes, 'additional'] } : s);
    });
  `);
  const client = name => fixture(p.dir, name, {
    commands: commands(name, 'ask silent force signOut events'),
  }, `
    const events = [];
    v.authentication.onDidChangeSessions(event => events.push(event.provider.id));
    const command = (id, handler) => v.commands.registerCommand('${name}.' + id, async () => {
      let result;
      try { result = await handler(); } catch { result = 'blocked'; }
      v.window.showInformationMessage(JSON.stringify(result));
    });
    const read = async options => (await v.authentication.getSession('test', ['email'], options))?.account.label ?? null;
    command('ask', () => read({ createIfNone: true }));
    command('silent', () => read({ silent: true }));
    command('force', () => read({ forceNewSession: true }));
    command('events', () => events);
    command('signOut', async () => {
      await v.commands.executeCommand('_signOutOfAccount', { providerId: 'test', accountLabel: 'Alice' });
      return 'done';
    });
  `);
  const h = await launch(t, p, provider, client('first'), client('second'));
  const read = async id => { h.command(id); return h.message(); };
  async function grant(name) {
    h.command(name + '.ask');
    const consent = await h.next('consent');
    assert.equal(consent.extension, 'local.' + name);
    assert.equal(consent.account, 'Alice');
    assert.doesNotMatch(JSON.stringify(consent), /private-token/);
    h.result(consent, undefined);
    assert.equal(await h.message(), 'Alice');
  }
  return { h, read, grant };
}

const signOut = 'codeGPUI.accounts.signOut';

test('generic providers require independent consent and sign-out removes only approved account sessions', async t => {
  const { h, read, grant } = await accounts(t);
  assert(h.ready.builtinCommands.some(command => command.id === signOut));
  await grant('first');
  assert.equal(await read('first.silent'), 'Alice');
  assert.equal(await read('second.silent'), null);
  await grant('second');
  h.command(signOut);
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(item => item.label), ['Alice', 'Bob']);
  h.result(pick, 0);
  const cancel = await h.next('modalMessage');
  assert.match(cancel.text, /Alice/);
  assert.match(cancel.detail, /Sessions: 2/);
  assert.match(cancel.detail, /local.first, local.second/);
  assert.doesNotMatch(JSON.stringify([pick, cancel]), /private-token/);
  h.result(cancel, undefined, false);
  assert.deepEqual((await read('provider.status')).removed, []);
  assert.equal(await read('first.silent'), 'Alice');
  h.command('second.signOut');
  const confirm = await h.next('modalMessage');
  assert.deepEqual(confirm.buttons.map(b => b.label), ['Sign Out']);
  h.result(confirm, confirm.buttons[0].handle);
  assert.match((await h.next('message')).text, /Signed out of Alice/);
  assert.equal(await h.message(), 'done');
  assert.deepEqual(await read('provider.status'), { removed: ['one', 'two'], active: ['three'] });
  assert.deepEqual(await read('first.events'), ['test', 'test']);
  assert.deepEqual(await read('second.events'), ['test', 'test']);
  h.command('provider.restore');
  assert.equal(await read('first.silent'), null);
  assert.equal(await read('second.silent'), null);
  await grant('first');
  await h.stop();
});

test('removed sessions and disposed providers invalidate grants and late consent replies', async t => {
  const { h, read, grant } = await accounts(t);
  await grant('first');
  h.command('second.ask');
  const stale = await h.next('consent');
  h.command('provider.expire');
  assert.equal(await h.message(), 'blocked');
  h.result(stale);
  h.command('provider.restore');
  assert.equal(await read('first.silent'), null);
  assert.equal(await read('second.silent'), null);
  await grant('first');
  h.command('second.ask');
  const old = await h.next('consent');
  h.command('provider.dispose');
  assert.equal(await h.message(), 'blocked');
  assert.equal(await read('second.silent'), 'blocked');
  h.command('provider.register');
  h.result(old);
  assert.equal(await read('first.silent'), null);
  assert.equal(await read('second.silent'), null);
  await grant('second');
  await h.stop();
});

test('unregister cancels account picks and sign-out cannot act on replacement providers', async t => {
  const { h, read, grant } = await accounts(t);
  await grant('first');
  h.command(signOut);
  const pick = await h.next('pick');
  h.command('provider.dispose');
  assert.equal((await h.next('dismissPick')).requestId, pick.requestId);
  h.command('provider.register');
  h.result(pick, 0);
  await grant('first');
  h.command('first.signOut');
  const prompt = await h.next('modalMessage');
  h.command('provider.dispose');
  assert.equal(await h.message(), 'done');
  h.command('provider.register');
  h.result(prompt, prompt.buttons[0].handle);
  assert.equal(await read('first.silent'), null);
  assert.deepEqual((await read('provider.status')).removed, []);
  assert(!h.pendingTypes().includes('modalMessage'));
  await h.stop();
});

test('a newly created session with extra scopes needs fresh consent before sharing', async t => {
  const { h, read } = await accounts(t);
  for (const allowed of [false, true]) {
    h.command('first.force');
    const request = await h.next('consent');
    assert.deepEqual(request.scopes, ['email']);
    h.result(request);
    const more = await h.next('consent');
    assert.equal(more.account, 'Created');
    assert.deepEqual(more.scopes, ['email', 'admin']);
    assert.doesNotMatch(JSON.stringify(more), /private-token/);
    h.result(more, undefined, allowed);
    assert.equal(await h.message(), allowed ? 'Created' : 'blocked');
    assert.equal(await read('first.silent'), allowed ? 'Created' : null);
    assert.equal(await read('second.silent'), null);
  }
  await h.stop();
});

test('consent and sign-out recheck the selected session even if the provider omitted its event', async t => {
  const { h, read } = await accounts(t);
  h.command('first.ask');
  const consent = await h.next('consent');
  h.command('provider.widen');
  await read('provider.status');
  h.result(consent);
  assert.equal(await h.message(), 'blocked');
  assert.equal(await read('first.silent'), null);
  h.command('first.signOut');
  const prompt = await h.next('modalMessage');
  h.command('provider.widen');
  await read('provider.status');
  h.result(prompt, prompt.buttons[0].handle);
  assert.equal((await h.next('message')).level, 'warn');
  assert.equal(await h.message(), 'done');
  assert.deepEqual((await read('provider.status')).removed, []);
  await h.stop();
});

test('provider removal failures are redacted and do not report a successful sign-out', async t => {
  const { h, read, grant } = await accounts(t);
  await grant('first');
  h.command('provider.fail');
  h.command('first.signOut');
  const prompt = await h.next('modalMessage');
  h.result(prompt, prompt.buttons[0].handle);
  const warning = await h.next('message');
  assert.equal(warning.level, 'warn');
  assert.doesNotMatch(warning.text, /private-token/);
  assert.equal(await h.message(), 'done');
  assert.deepEqual((await read('provider.status')).removed, []);
  assert.doesNotMatch(await h.stop(), /private-token/);
});
