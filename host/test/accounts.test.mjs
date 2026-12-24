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

test('a provider decides what the challenge of a server means', async t => {
  const p = project(t);
  const provider = (id, supportsChallenges) => fixture(p.dir, id, { authentication: [{ id, label: id }] }, `
    const sessions = [];
    context.subscriptions.push(v.authentication.registerAuthenticationProvider('${id}', '${id}', {
      onDidChangeSessions: new v.EventEmitter().event,
      getSessions: () => sessions,
      createSession() { throw new Error('This needs scopes'); },
      removeSession() {},
      getSessionsFromChallenges: () => sessions,
      createSessionFromChallenges({ challenges, fallbackScopes }) {
        sessions.push({ id: 's', scopes: [challenges[0].params.scope, ...fallbackScopes], accessToken: 'dummy', account: { id: '1', label: 'Sam' } });
        return sessions[0];
      },
    }, { supportsChallenges: ${supportsChallenges} }));`);
  const client = fixture(p.dir, 'client', { commands: [{ command: 'test.challenge', title: 'Sign in' }] }, `
    v.commands.registerCommand('test.challenge', async id => {
      const request = { wwwAuthenticate: 'Bearer scope="birds"', fallbackScopes: ['nests'] };
      try {
        const session = await v.authentication.getSession(id, request, { createIfNone: true });
        const again = await v.authentication.getSession(id, request, { silent: true });
        v.window.showInformationMessage(JSON.stringify([session.scopes, again?.id]));
      } catch (error) { v.window.showInformationMessage(JSON.stringify(error.message)); }
    });`);
  const h = await launch(t, p, provider('knows', true), provider('plain', false), client);
  h.send({ type: 'command', id: 'test.challenge', args: ['knows'] });
  const question = await h.next('consent');
  assert.deepEqual(question.scopes, ['nests']);
  h.result(question, undefined, true);
  assert.deepEqual(await h.message(), [['birds', 'nests'], 's']);
  h.send({ type: 'command', id: 'test.challenge', args: ['plain'] });
  assert.match(await h.message(), /'plain' does not support getting sessions from challenges/);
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

async function accounts(t, p = project(t)) {
  const commands = (prefix, names) => names.split(' ').map(name => ({ command: prefix + '.' + name, title: name }));
  const provider = () => fixture(p.dir, 'provider', {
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
    commands: commands(name, 'ask silent force signOut events wait'),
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
    command('wait', () => read());
    command('signOut', async () => {
      await v.commands.executeCommand('_signOutOfAccount', { providerId: 'test', accountLabel: 'Alice' });
      return 'done';
    });
  `);
  const extensions = p.extensions ??= [provider(), client('first'), client('second')];
  const h = await launch(t, p, ...extensions);
  const read = async id => { h.command(id); return h.message(); };
  // Allow the sign-in, and choose the account in the list.
  async function choose(name) {
    h.command(name + '.ask');
    const consent = await h.next('consent');
    assert.equal(consent.extension, 'local.' + name);
    assert.equal(consent.name, name);
    assert.equal(consent.account, undefined);
    assert.doesNotMatch(JSON.stringify(consent), /private-token/);
    h.result(consent, undefined);
    const pick = await h.next('pick');
    assert.deepEqual(pick.items.map(item => item.label), ['Alice', 'Bob', 'Sign in to another account']);
    assert.doesNotMatch(JSON.stringify(pick), /private-token/);
    return pick;
  }
  async function grant(name) {
    h.result(await choose(name), 0);
    assert.equal(await h.message(), 'Alice');
  }
  // What the Accounts button shows once it matches.
  async function shown(matches) {
    for (;;) {
      const state = await h.next('accounts');
      assert.doesNotMatch(JSON.stringify(state), /private-token/);
      if (matches(state)) return state;
    }
  }
  // A list of the workbench, answered with the names or a button.
  async function list(answer) {
    let shown;
    do shown = await h.next('pick'); while (!shown.options.live?.opening);
    const { session, revision } = shown.options.live;
    const event = (action, more) => h.send({ type: 'quickInput', session, revision, action, ...more });
    const handle = label => shown.items.find(item => item.label === label).handle;
    if (Array.isArray(answer)) {
      event('selection', { value: answer.map(handle) });
      event('accept');
    } else if (answer?.item) {
      const at = handle(answer.item);
      event('button', { item: at, handle: shown.items.find(item => item.handle === at).buttons.findIndex(b => b.tooltip.startsWith(answer.button)) });
    } else event(answer === 'back' ? 'button' : 'hide', { handle: -1 });
    const picked = handle => shown.canPickMany ? shown.options.selectedRows.includes(handle) : undefined;
    return { title: shown.title, items: shown.items.map(({ handle, label, description }) => ({ label, description, picked: picked(handle) })) };
  }
  return { h, read, grant, choose, shown, list };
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
  assert.match(cancel.detail, /Used by: first, second/);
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
  // Once for the choice of the account, and once for each session.
  assert.deepEqual(await read('first.events'), ['test', 'test', 'test']);
  assert.deepEqual(await read('second.events'), ['test', 'test', 'test']);
  h.command('provider.restore');
  assert.equal(await read('first.silent'), null);
  assert.equal(await read('second.silent'), null);
  await grant('first');
  await h.stop();
});

test('removed sessions and disposed providers end open questions, and the choice for an account stays', async t => {
  const { h, read, grant } = await accounts(t);
  await grant('first');
  h.command('second.ask');
  const stale = await h.next('consent');
  h.command('provider.expire');
  assert.equal(await h.message(), 'blocked');
  h.result(stale);
  assert.equal(await read('first.silent'), null);
  h.command('provider.restore');
  assert.equal(await read('first.silent'), 'Alice');
  assert.equal(await read('second.silent'), null);
  h.command('second.ask');
  const old = await h.next('consent');
  h.command('provider.dispose');
  assert.equal(await h.message(), 'blocked');
  assert.equal(await read('second.silent'), 'blocked');
  h.command('provider.register');
  h.result(old);
  assert.equal(await read('first.silent'), 'Alice');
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
  h.command('first.signOut');
  const prompt = await h.next('modalMessage');
  h.command('provider.dispose');
  assert.equal(await h.message(), 'done');
  h.command('provider.register');
  h.result(prompt, prompt.buttons[0].handle);
  assert.equal(await read('first.silent'), 'Alice');
  assert.deepEqual((await read('provider.status')).removed, []);
  assert(!h.pendingTypes().includes('modalMessage'));
  await h.stop();
});

test('a new session needs an answer, and the extension keeps its account', async t => {
  const { h, read } = await accounts(t);
  for (const allowed of [false, true]) {
    h.command('first.force');
    const request = await h.next('consent');
    assert.deepEqual(request.scopes, ['email']);
    assert.equal(request.again, true);
    h.result(request, undefined, allowed);
    assert.equal(await h.message(), allowed ? 'Created' : 'blocked');
    assert.equal(await read('first.silent'), allowed ? 'Created' : null);
    assert.equal(await read('second.silent'), null);
  }
  await h.stop();
});

test('a choice and a sign-out recheck the session even if the provider omitted its event', async t => {
  const { h, read, choose } = await accounts(t);
  const pick = await choose('first');
  h.command('provider.widen');
  await read('provider.status');
  h.result(pick, 0);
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

test('a request without a question waits in the Accounts menu until somebody answers it', async t => {
  const { h, read, shown } = await accounts(t);
  assert.equal(await read('first.wait'), null);
  assert.equal(await read('first.wait'), null);
  assert.equal(await read('second.wait'), null);
  const state = await shown(state => state.requests.length === 2 && state.providers[0].accounts.length);
  assert.deepEqual(state.providers, [{ id: 'test', label: 'Local', accounts: ['Alice', 'Bob'] }]);
  assert.deepEqual(state.requests.map(({ title, access }) => ({ title, access })), [
    { title: 'Grant access to Local for first... (1)', access: true },
    { title: 'Grant access to Local for second... (1)', access: true },
  ]);
  // Leaving the list keeps the request.
  h.send({ type: 'accountAction', action: 'request', id: state.requests[0].id });
  h.result(await h.next('pick'), undefined, false);
  h.send({ type: 'accountAction', action: 'request', id: state.requests[0].id });
  const pick = await h.next('pick');
  assert.equal(pick.title, "The extension 'first' wants to access a Local account");
  h.result(pick, 0);
  assert.deepEqual((await shown(state => state.requests.length === 1)).requests[0].id, state.requests[1].id);
  assert.equal(await read('first.wait'), 'Alice');
  // Without a session there is nothing to allow yet.
  h.command('provider.expire');
  await shown(state => !state.requests.length);
  assert.equal(await read('second.wait'), null);
  const [request] = (await shown(state => state.requests.length)).requests;
  assert.equal(request.title, 'Sign in with Local to use second (1)');
  h.send({ type: 'accountAction', action: 'request', id: request.id });
  await shown(state => !state.requests.length && state.providers[0].accounts.includes('Created'));
  assert.equal(await read('second.wait'), 'Created');
  await h.stop();
});

test('people see and change which extensions use an account, also after a restart', async t => {
  const p = project(t);
  let { h, read, grant, list, shown } = await accounts(t, p);
  await grant('first');
  await grant('second');
  assert.deepEqual((await shown(state => state.clients.length === 2)).clients, ['local.first', 'local.second']);
  await h.stop();
  ({ h, read, grant, list } = await accounts(t, p));
  assert.equal(await read('first.silent'), 'Alice');
  const used = /^Last used this account /;
  h.command('workbench.action.manageAccounts');
  assert.deepEqual((await list(['Alice'])).items, [
    { label: 'Alice', description: 'Local', picked: undefined }, { label: 'Bob', description: 'Local', picked: undefined },
  ]);
  assert.equal((await list('back')).title, "Manage 'Alice'");
  await list(['Alice']);
  await list(['Manage Trusted Extensions']);
  const trusted = await list(['second']);
  assert.equal(trusted.title, 'Manage Trusted Extensions');
  assert.deepEqual(trusted.items.map(item => [item.label, item.picked]), [['second', true], ['first', true]]);
  for (const item of trusted.items) assert.match(item.description, used);
  assert.equal(await read('first.silent'), null);
  assert.equal(await read('second.silent'), 'Alice');
  // The gear of a row leads to the account that the extension prefers.
  h.send({ type: 'accountAction', action: 'trust', provider: 'test', account: 'Alice' });
  await list({ item: 'second', button: 'Manage account' });
  const accountsOf = await list(['Bob']);
  assert.equal(accountsOf.title, "'second' Account Preferences For This Workspace");
  assert.deepEqual(accountsOf.items.map(item => [item.label, item.description]),
    [['Alice', 'Current account'], ['Bob', undefined], ['Use a new account...', undefined]]);
  // Bob has no session for these scopes, and Alice is still allowed.
  assert.equal(await read('second.silent'), 'Alice');
  h.command('_manageAccountPreferencesForExtension');
  assert.deepEqual((await list(['second'])).items.map(item => item.label), ['first', 'second']);
  assert.deepEqual((await list()).items[1], { label: 'Bob', description: 'Current account', picked: undefined });
  h.command('workbench.action.removeDynamicAuthenticationProviders');
  const none = await h.next('modalMessage');
  assert.equal(none.text, 'No dynamic authentication providers');
  h.result(none);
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
