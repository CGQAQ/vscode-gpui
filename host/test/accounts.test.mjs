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
