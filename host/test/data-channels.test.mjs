import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

function fixture(p, name, activate, proposals, commands, contributes = {}) {
  const root = join(p.dir, name);
  mkdirSync(root);
  writeFileSync(join(root, 'package.json'), JSON.stringify({
    publisher: 'local', name, version: '1.0.0', engines: { vscode: '^1.150.0' },
    main: 'extension.cjs', enabledApiProposals: proposals,
    contributes: { ...contributes, commands: commands.map(command => ({ command, title: command })) },
  }));
  writeFileSync(join(root, 'extension.cjs'), "const v = require('vscode'); exports.activate = " + activate.toString());
  return root;
}

function provider(context) {
  let created = 0, disposed = 0, title = 'Initial', kind = 'issue';
  const changes = new v.EventEmitter();
  const registration = v.window.registerLinkPresentationProvider('issues', {
    provideLinkPresentationWatcher(uri) {
      created++;
      return {
        get presentation() {
          return { kind, title, reference: uri.path, status: { kind: 'open', label: 'Open' } };
        },
        onDidChangePresentation: changes.event,
        dispose() { disposed++; },
      };
    },
  });
  context.subscriptions.push(changes, registration);
  return {
    unregister() { registration.dispose(); },
    update() { title = 'Updated'; changes.fire(); },
    mismatch() { kind = 'branch'; changes.fire(); },
    counts() { return [created, disposed]; },
  };
}

function consumer(context) {
  const resource = v.Uri.parse('demo://server/42');
  const extension = () => v.extensions.getExtension('local.provider');
  const watch = () => v.window.createLinkPresentationWatcher('issues', resource);
  const once = watcher => new Promise(resolve => {
    const listener = watcher.onDidChangePresentation(() => {
      if (watcher.presentation.isLoading) return;
      listener.dispose();
      resolve(watcher.presentation);
    });
  });
  let first, second, events = 0;
  context.subscriptions.push(v.window.onDidChangeLinkPresentationRules(() => events++));
  const command = (id, run) => context.subscriptions.push(v.commands.registerCommand(id, async () => {
    v.window.showInformationMessage(JSON.stringify(await run()));
  }));
  command('links.inspect', () => {
    const rules = v.window.linkPresentationRules.map(r => [r.id, r.kind, r.uriPattern.flags, r.uriPattern.test(resource.toString())]);
    let rejected = false;
    try { v.window.createLinkPresentationWatcher('issues', v.Uri.parse('demo://other/42')).dispose(); }
    catch { rejected = true; }
    return [rules, extension().isActive, rejected, events];
  });
  command('links.watch', async () => {
    first = watch();
    second = watch();
    context.subscriptions.push(first, second);
    const initial = first.presentation;
    const [a, b] = await Promise.all([once(first), once(second)]);
    return [initial, a, b, extension().exports.counts()];
  });
  command('links.change', async () => {
    first.dispose();
    const next = once(second);
    extension().exports.update();
    const updated = await next;
    const third = watch();
    const cached = third.presentation;
    third.dispose();
    return [first.presentation.title, updated.title, cached.title, cached.isLoading, extension().exports.counts()];
  });
  command('links.disable', async () => {
    await v.workspace.getConfiguration('links').update('enabled', false, v.ConfigurationTarget.Workspace);
    let rejected = false;
    try { watch().dispose(); } catch { rejected = true; }
    return [events, v.window.linkPresentationRules.length, rejected, extension().exports.counts()];
  });
  command('links.enable', async () => {
    const next = once(second);
    await v.workspace.getConfiguration('links').update('enabled', true, v.ConfigurationTarget.Workspace);
    return [events, (await next).title, extension().exports.counts()];
  });
  command('links.replay', async () => {
    second = watch();
    context.subscriptions.push(second);
    const data = [];
    const listener = second.onDidChangePresentation(() => {
      data.push([second.presentation.title, !!second.presentation.isLoading]);
    });
    await once(second);
    listener.dispose();
    return data;
  });
  command('links.unregister', () => {
    const provider = extension().exports;
    provider.unregister();
    provider.unregister();
    return provider.counts();
  });
  command('links.mismatch', async () => {
    const next = once(second);
    extension().exports.mismatch();
    const result = await next;
    return [result.kind, result.status.kind, result.title];
  });
}

function linkFixtures(p) {
  const rule = { id: 'issues', kind: 'issue', uriPattern: '^demo://SERVER/[0-9]+$', enablement: 'links.enabled' };
  return [
    fixture(p, 'consumer', consumer, ['linkPresentation'],
      ['links.inspect', 'links.watch', 'links.change', 'links.disable', 'links.enable', 'links.replay', 'links.mismatch', 'links.unregister']),
    fixture(p, 'provider', provider, ['linkPresentation'], [], {
      configuration: { properties: { 'links.enabled': { type: 'boolean', default: true } } },
      linkPresentationProviders: [
        rule, { ...rule, id: 'files', kind: 'file' }, { ...rule, id: 'unanchored', uriPattern: '.*' },
        { ...rule, id: 'invalid', uriPattern: '^[$' },
      ],
    }),
  ];
}

test('link rules drive lazy activation, shared live watchers, disposal and settings refresh', async t => {
  const p = project(t);
  const h = await launch(t, p, ...linkFixtures(p));
  const run = id => { h.command('links.' + id); return h.message(); };
  assert.deepEqual(await run('inspect'), [[['issues', 'issue', 'i', true]], false, true, 0]);
  const value = { kind: 'issue', title: 'Initial', reference: '/42', status: { kind: 'open', label: 'Open' } };
  assert.deepEqual(await run('watch'), [{ kind: 'issue', isLoading: true }, value, value, [1, 0]]);
  assert.deepEqual(await run('change'), ['Initial', 'Updated', 'Updated', true, [1, 0]]);
  assert.deepEqual(await run('disable'), [1, 0, true, [1, 1]]);
  assert.deepEqual(await run('enable'), [2, 'Updated', [2, 1]]);
  assert.deepEqual(await run('unregister'), [2, 2]);
  await h.stop();
});

test('profile cache replays while loading and discards presentations of the wrong kind', async t => {
  const p = project(t);
  const fixtures = linkFixtures(p);
  const first = await launch(t, p, ...fixtures);
  first.command('links.watch');
  await first.message();
  first.command('links.change');
  await first.message();
  await first.stop();
  const second = await launch(t, p, ...fixtures);
  second.command('links.replay');
  assert.deepEqual(await second.message(), [['Updated', true], ['Initial', false]]);
  second.command('links.mismatch');
  assert.deepEqual(await second.message(), ['issue', 'error', null]);
  await second.stop();
  const third = await launch(t, p, ...fixtures);
  third.command('links.replay');
  assert.deepEqual(await third.message(), [['Initial', false]]);
  await third.stop();
});

test('proposal gates remain enforced for undeclared consumers and providers', async t => {
  const p = project(t);
  const denied = fixture(p, 'denied', function activate() {
    v.commands.registerCommand('links.denied', () => {
      const check = fn => {
        try { fn(); } catch (error) { return /CANNOT use API proposal/.test(error.message); }
        return false;
      };
      v.window.showInformationMessage(JSON.stringify([
        check(() => v.env.getDataChannel('example')),
        check(() => v.window.linkPresentationRules),
        check(() => v.window.registerLinkPresentationProvider('blocked', {})),
        check(() => v.window.createLinkPresentationWatcher('blocked', v.Uri.parse('demo://any'))),
      ]));
    });
  }, [], ['links.denied'], {
    linkPresentationProviders: [{ id: 'blocked', kind: 'issue', uriPattern: '^demo://.*$' }],
  });
  const h = await launch(t, p, denied, ...linkFixtures(p));
  h.command('links.denied');
  assert.deepEqual(await h.message(), [true, true, true, true]);
  h.command('links.inspect');
  assert.deepEqual((await h.message())[0].map(r => r[0]), ['issues']);
  await h.stop();
});

function recorder(context) {
  const key = 'editor.inlineSuggest.logChangeReason.commandId';
  const channel = v.env.getDataChannel('structuredLogger:' + key);
  const events = [];
  let version;
  context.subscriptions.push(
    v.workspace.onDidChangeTextDocument(({ document }) => { version = document.version; }),
    v.env.getDataChannel('other').onDidReceiveData(() => events.push('other')),
    channel.onDidReceiveData(({ data }) => {
      const uri = v.Uri.from(data.modelUri);
      events.push([data.sourceId, data.source, version, data.modelVersion, uri.scheme === 'file' ? uri.fsPath : uri.toString(),
        typeof data.time, Object.hasOwn(data, 'text')]);
    }),
  );
  for (const action of ['start', 'stop', 'read']) {
    context.subscriptions.push(v.commands.registerCommand('record.' + action, async () => {
      if (action !== 'read') await v.commands.executeCommand('setContext', 'structuredLogger.enabled:' + key, action === 'start');
      v.window.showInformationMessage(JSON.stringify(events.splice(0)));
    }));
  }
}

test('data channel emits visible edit metadata after model updates, only when requested', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture(p, 'recorder', recorder, ['dataChannels'],
    ['record.start', 'record.stop', 'record.read']), 'test/virtual-fixture');
  const run = id => { h.command('record.' + id); return h.message(); };
  const point = { line: 0, character: 0 };
  const edit = (version, active = true) => h.send({
    type: 'document', active, path: active ? p.path : join(p.root, 'hidden.js'), version,
    anchor: point, activePosition: point, languageId: 'javascript', text: 'version ' + version,
  });
  assert.deepEqual(await run('read'), []);
  edit(1);
  edit(2);
  assert.deepEqual(await run('start'), []);
  edit(3);
  edit(3);
  edit(1);
  edit(1, false);
  edit(2, false);
  assert.deepEqual(await run('stop'), [['TextModel.setChangeReason', 'unknown', 3, 3, p.path, 'number', false]]);
  edit(4);
  assert.deepEqual(await run('start'), []);
  h.command('test.openScratch');
  const open = await h.next('virtualDocument');
  const { uri, model } = open;
  h.send({ type: 'tabs', active: 0, tabs: [{ id: 'scratch', kind: 'virtual', uri, title: 'notes.txt' }] });
  h.result(open);
  h.send({ type: 'virtualChanged', uri, model, version: 2, text: 'edited', dirty: true });
  h.send({ type: 'virtualChanged', uri, model: 'obsolete', version: 3, text: 'stale', dirty: true });
  assert.deepEqual(await run('read'), [['TextModel.setChangeReason', 'unknown', 2, 2, uri, 'number', false]]);
  await h.stop();
});
