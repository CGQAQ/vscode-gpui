import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

function fixture(p, name, contributes, activate, options = {}) {
  const dir = join(p.dir, name);
  mkdirSync(dir);
  writeFileSync(join(dir, 'package.json'), JSON.stringify({
    name, publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'extension.cjs', contributes, ...options,
  }));
  writeFileSync(join(dir, 'extension.cjs'), "const v = require('vscode'); exports.activate = " + activate.toString());
  return dir;
}

const provider = { vendor: 'offline', displayName: 'Local models' };

function echo(context) {
  const change = new v.EventEmitter();
  let id = 'echo', finish;
  const registration = v.lm.registerLanguageModelChatProvider('offline', {
    onDidChangeLanguageModelChatInformation: change.event,
    provideLanguageModelChatInformation({ silent }) {
      if (!silent) throw new Error('Discovery must be silent');
      return [{ id, name: 'Echo', version: 'v1', family: 'demo', maxInputTokens: 120,
        maxOutputTokens: 80, capabilities: { toolCalling: true } }];
    },
    provideTokenCount(_, value) { return (typeof value === 'string' ? value : value.content[0].value).length; },
    async provideLanguageModelChatResponse(info, messages, options, progress, token) {
      const input = messages[0].content[0].value;
      if (input === 'fail') throw v.LanguageModelError.RateLimited('busy', 2500);
      progress.report(new v.LanguageModelTextPart(info.id + ':' + input));
      if (input === 'pause') {
        await new Promise(resolve => { finish = resolve; });
        progress.report(new v.LanguageModelToolCallPart('call', 'test', { n: 1 }));
        progress.report(new v.LanguageModelDataPart(new Uint8Array([0, 255, 4]), 'application/octet-stream'));
        progress.report(new v.LanguageModelTextPart(options.requestInitiator + ':' + options.modelOptions.suffix));
      } else if (input === 'wait') {
        // Deliberately ignore cancellation after acknowledging it.
        await new Promise(() => token.onCancellationRequested(() => v.window.showInformationMessage('"cancelled"')));
      }
    },
  });
  context.subscriptions.push(change, registration,
    v.commands.registerCommand('fixture.release', () => finish()),
    v.commands.registerCommand('fixture.unregister', () => registration.dispose()),
    v.commands.registerCommand('fixture.update', value => { id = value; change.fire(); }));
}

async function run(t, action, { providers = p => [fixture(p, 'models', { languageModelChatProviders: [provider] }, echo)], env, client } = {}) {
  const p = project(t);
  p.env = env;
  const dir = fixture(p, 'consumer', { commands: [{ command: 'client.run', title: 'Use model' }] }, context => {
    const run = require('./run.cjs');
    context.subscriptions.push(v.commands.registerCommand('client.run', async () => {
      const value = await run(v, context);
      return v.window.showInformationMessage(JSON.stringify(value));
    }));
  }, client);
  writeFileSync(join(dir, 'run.cjs'), 'module.exports = ' + action.toString());
  const h = await launch(t, p, dir, ...providers(p));
  h.command('client.run');
  return h;
}

test('model selectors activate a declared provider and expose metadata and token counting', async t => {
  const h = await run(t, async v => {
    const active = () => v.extensions.getExtension('local.models').isActive;
    const before = active();
    const none = await v.lm.selectChatModels({ vendor: 'other' });
    const after = active();
    const [model] = await v.lm.selectChatModels({ vendor: 'offline', version: 'v1', id: 'echo', family: 'demo' });
    const query = async selector => (await v.lm.selectChatModels(selector)).length;
    return [before, none, after, active(), model.id, model.vendor, model.maxInputTokens,
      model.capabilities.supportsToolCalling, await model.countTokens('abc'),
      await model.countTokens(v.LanguageModelChatMessage.User('hello')),
      await query({ family: 'other' }), await query({ version: 'next' }), await query({ id: 'other' })];
  });
  assert.deepEqual(await h.message(), [false, [], false, true, 'echo', 'offline', 120, true, 3, 5, 0, 0, 0]);
  await h.stop();
});

test('model requests stream text, tool calls and binary parts before the provider finishes', async t => {
  const h = await run(t, async v => {
    const [model] = await v.lm.selectChatModels();
    const response = await model.sendRequest([v.LanguageModelChatMessage.User('pause')], { modelOptions: { suffix: 'done' } });
    const parts = [];
    for await (const part of response.stream) {
      if (part instanceof v.LanguageModelTextPart) parts.push(part.value);
      if (part instanceof v.LanguageModelToolCallPart) parts.push([part.name, part.callId, part.input]);
      if (part instanceof v.LanguageModelDataPart) parts.push([part.mimeType, [...part.data]]);
      if (parts.length === 1) await v.commands.executeCommand('fixture.release');
    }
    return [parts, await Array.fromAsync(response.text)];
  });
  assert.deepEqual(await h.message(), [
    ['echo:pause', ['test', 'call', { n: 1 }], ['application/octet-stream', [0, 255, 4]], 'local.consumer:done'],
    ['echo:pause', 'local.consumer:done'],
  ]);
  await h.stop();
});

test('a provider rejection retains the typed error and retryAfter in the response stream', async t => {
  const h = await run(t, async v => {
    const [model] = await v.lm.selectChatModels();
    const response = await model.sendRequest([v.LanguageModelChatMessage.User('fail')]);
    try { await Array.fromAsync(response.text); }
    catch (err) { return [err instanceof v.LanguageModelError, err.code, err.message, err.retryAfter]; }
  });
  assert.deepEqual(await h.message(), [true, 'RateLimited', 'busy', 2500]);
  await h.stop();
});

test('cancellation after the first chunk reaches only its provider and closes a non-cooperative stream', async t => {
  const h = await run(t, async v => {
    const [model] = await v.lm.selectChatModels();
    const source = new v.CancellationTokenSource();
    const response = await model.sendRequest([v.LanguageModelChatMessage.User('wait')], {}, source.token);
    const other = await model.sendRequest([v.LanguageModelChatMessage.User('parallel')]);
    try {
      for await (const part of response.text) if (part === 'echo:wait') source.cancel();
    } catch (err) {
      return [err.name, await Array.fromAsync(other.text)];
    } finally { source.dispose(); }
  });
  const results = [await h.message(), await h.message()];
  assert.ok(results.includes('cancelled'));
  assert.deepEqual(results.find(Array.isArray), ['Canceled', ['echo:parallel']]);
  await h.stop();
});

test('model changes invalidate stale handles, notify for identifier changes only, and remove disposed providers', async t => {
  const h = await run(t, async v => {
    const [old] = await v.lm.selectChatModels();
    const changes = [];
    const listener = v.lm.onDidChangeChatModels(() => changes.push(true));
    await v.commands.executeCommand('fixture.update', 'echo');
    await v.lm.selectChatModels();
    await v.commands.executeCommand('fixture.update', 'new');
    const ids = (await v.lm.selectChatModels()).map(m => m.id);
    let stale;
    try { await old.sendRequest([v.LanguageModelChatMessage.User('test')]); }
    catch (err) { stale = err.code; }
    await v.commands.executeCommand('fixture.unregister');
    const after = (await v.lm.selectChatModels()).length;
    listener.dispose();
    return [ids, stale, after, changes.length];
  }, { providers: p => [fixture(p, 'models', { languageModelChatProviders: provider }, echo)] });
  assert.deepEqual(await h.message(), [['new'], 'NotFound', 0, 2]);
  await h.stop();
});

test('disabled extensions cannot advertise models', async t => {
  const h = await run(t, async v => (await v.lm.selectChatModels()).length,
    { env: { CODE_GPUI_DISABLED_EXTENSIONS: '["local.models"]' } });
  assert.equal(await h.message(), 0);
  await h.stop();
});

test('discovery skips unregistered and mismatched vendors without prompting for protected models', async t => {
  const h = await run(t, async v => {
    await v.extensions.getExtension('local.undeclared').activate();
    return (await v.lm.selectChatModels()).map(m => m.id);
  }, { providers: p => [
    fixture(p, 'undeclared', {}, context => {
      for (const vendor of ['not-declared', 'declared-elsewhere']) {
        context.subscriptions.push(v.lm.registerLanguageModelChatProvider(vendor, {
          provideLanguageModelChatInformation() { return [{ id: 'fake', capabilities: {} }]; },
        }));
      }
    }),
    fixture(p, 'other', { languageModelChatProviders: {
      vendor: 'declared-elsewhere', displayName: 'Other',
    } }, () => {}),
    fixture(p, 'guarded', { languageModelChatProviders: provider }, context => {
      context.subscriptions.push(v.lm.registerLanguageModelChatProvider('offline', {
        provideLanguageModelChatInformation() {
          return [
            { id: 'private', capabilities: {}, requiresAuthorization: { label: 'Private' } },
            { id: 'open', capabilities: {} },
          ];
        },
      }));
    }, { enabledApiProposals: ['chatProvider'] }),
  ] });
  assert.deepEqual(await h.message(), ['private', 'open']);
  await h.stop();
});

test('disposing the provider cancels pending requests even when the provider never resolves', async t => {
  const h = await run(t, async v => {
    const [model] = await v.lm.selectChatModels();
    const response = await model.sendRequest([v.LanguageModelChatMessage.User('wait')]);
    try {
      for await (const text of response.text) await v.commands.executeCommand('fixture.unregister');
    } catch (err) {
      return [err.name, await v.lm.selectChatModels()];
    }
  });
  const events = [await h.message(), await h.message()];
  assert.ok(events.includes('cancelled'));
  assert.deepEqual(events.find(Array.isArray), ['Canceled', []]);
  await h.stop();
});

test('unregistering a model cancels its pending token count even when the provider never resolves', async t => {
  const h = await run(t, async v => {
    const [model] = await v.lm.selectChatModels();
    try { return await model.countTokens('private input'); }
    catch (error) { return error.name; }
  }, { providers: p => [fixture(p, 'models', { languageModelChatProviders: [provider] }, context => {
    const registration = v.lm.registerLanguageModelChatProvider('offline', {
      provideLanguageModelChatInformation() { return [{ id: 'echo', capabilities: {} }]; },
      provideTokenCount(_, input, token) {
        v.window.showInformationMessage(JSON.stringify(input));
        return new Promise(() => token.onCancellationRequested(() => v.window.showInformationMessage('"stopped"')));
      },
    });
    context.subscriptions.push(registration,
      v.commands.registerCommand('fixture.unregister', () => registration.dispose()));
  })] });
  assert.equal(await h.message(), 'private input');
  h.command('fixture.unregister');
  assert.deepEqual([await h.message(), await h.message()].sort(), ['Canceled', 'stopped']);
  await h.stop();
});

test('file ignore providers honor proposal checks, URI identity and disposal', async t => {
  const h = await run(t, async v => {
    const path = v.Uri.parse('test://workspace/private.txt');
    const provider = v.lm.registerIgnoredFileProvider({
      provideFileIgnored(uri) { return uri.toString() === path.toString(); },
    });
    let calls = 0;
    const fallback = v.lm.registerIgnoredFileProvider({
      provideFileIgnored() { calls++; return true; },
    });
    const before = await v.lm.fileIsIgnored(path);
    const other = await v.lm.fileIsIgnored(path.with({ path: '/visible.txt' }));
    provider.dispose();
    const after = await v.lm.fileIsIgnored(path);
    fallback.dispose();
    return [before, other, after, calls, await v.lm.fileIsIgnored(path)];
  }, { providers: () => [], client: { enabledApiProposals: ['chatParticipantPrivate', 'chatParticipantAdditions'] } });
  assert.deepEqual(await h.message(), [true, false, true, 1, false]);
  await h.stop();
});

test('a stable extension cannot access the proposed file ignore API', async t => {
  const h = await run(t, async v => {
    try { await v.lm.fileIsIgnored(v.Uri.parse('test://workspace/example')); }
    catch (e) { return e.message.includes('chatParticipantAdditions'); }
    return false;
  }, { providers: () => [] });
  assert.equal(await h.message(), true);
  await h.stop();
});

test('pre-cancelled requests reject without invoking the provider', async t => {
  const h = await run(t, async v => {
    const [model] = await v.lm.selectChatModels();
    const token = new v.CancellationTokenSource();
    token.cancel();
    try {
      const response = await model.sendRequest([v.LanguageModelChatMessage.User('skip')], {}, token.token);
      await Array.fromAsync(response.text);
    } catch (err) {
      return [err.name, await v.commands.executeCommand('fixture.calls')];
    } finally { token.dispose(); }
  }, { providers: p => [fixture(p, 'models', { languageModelChatProviders: provider }, context => {
    let calls = 0;
    context.subscriptions.push(v.lm.registerLanguageModelChatProvider('offline', {
      provideLanguageModelChatInformation() { return [{ id: 'echo', capabilities: {} }]; },
      provideLanguageModelChatResponse() { calls++; },
    }), v.commands.registerCommand('fixture.calls', () => calls));
  })] });
  assert.deepEqual(await h.message(), ['Canceled', 0]);
  await h.stop();
});

test('a provider change during discovery cannot publish stale results or start an event loop', async t => {
  const h = await run(t, async v => {
    const models = await v.lm.selectChatModels();
    return models.map(model => model.id);
  }, { providers: p => [fixture(p, 'models', { languageModelChatProviders: provider }, context => {
    const changes = new v.EventEmitter();
    let first = true;
    context.subscriptions.push(changes, v.lm.registerLanguageModelChatProvider('offline', {
      onDidChangeLanguageModelChatInformation: changes.event,
      async provideLanguageModelChatInformation() {
        const id = first ? 'stale' : 'current';
        first = false;
        changes.fire();
        return [{ id, capabilities: {} }];
      },
    }));
  })] });
  assert.deepEqual(await h.message(), ['current']);
  await h.stop();
});

test('a second registration cannot redirect token counts, cancel requests or dispose the owner', async t => {
  const h = await run(t, async v => {
    const [model] = await v.lm.selectChatModels();
    let calls = 0;
    const duplicate = v.lm.registerLanguageModelChatProvider('offline', {
      provideLanguageModelChatInformation() { return [{ id: 'echo', capabilities: {} }]; },
      provideTokenCount() { calls++; return 100; },
      provideLanguageModelChatResponse() { calls++; },
    });
    const message = v.LanguageModelChatMessage.User('check');
    const count = await model.countTokens(message);
    const ids = (await v.lm.selectChatModels()).map(m => m.id);
    duplicate.dispose();
    const response = await model.sendRequest([message]);
    return [count, ids, await model.countTokens(message), await Array.fromAsync(response.text), calls];
  });
  assert.deepEqual(await h.message(), [5, ['echo'], 5, ['echo:check'], 0]);
  await h.stop();
});

test('a provider can aggregate other vendors while its own lookup is in progress', async t => {
  const h = await run(t, async v => (await v.lm.selectChatModels({ vendor: 'aggregate' })).map(m => m.id), {
    providers: p => [
      fixture(p, 'models', { languageModelChatProviders: provider }, echo),
      fixture(p, 'aggregate', { languageModelChatProviders: { vendor: 'aggregate' } }, context => {
        context.subscriptions.push(v.lm.registerLanguageModelChatProvider('aggregate', {
          async provideLanguageModelChatInformation() {
            const others = (await v.lm.selectChatModels()).filter(m => m.vendor !== 'aggregate');
            return others.map(m => ({ id: 'proxy-' + m.id, capabilities: {} }));
          },
        }));
      }),
    ],
  });
  assert.deepEqual(await h.message(), ['proxy-echo']);
  await h.stop();
});

test('failed rediscovery stops new requests until a provider recovers', async t => {
  const h = await run(t, async v => {
    const [model] = await v.lm.selectChatModels();
    await v.commands.executeCommand('fixture.break', true);
    const failed = await v.lm.selectChatModels();
    let error;
    try { await model.sendRequest([v.LanguageModelChatMessage.User('stale')]); }
    catch (err) { error = err.code; }
    let count;
    try { await model.countTokens('stale'); }
    catch (err) { count = err.code; }
    await v.commands.executeCommand('fixture.break', false);
    return [failed, error, count, (await v.lm.selectChatModels()).map(m => m.id)];
  }, { providers: p => [fixture(p, 'models', { languageModelChatProviders: provider }, context => {
    let broken = false;
    context.subscriptions.push(v.lm.registerLanguageModelChatProvider('offline', {
      provideLanguageModelChatInformation() {
        if (broken) throw new Error('model unavailable');
        return [{ id: 'echo', capabilities: {} }];
      },
    }), v.commands.registerCommand('fixture.break', value => { broken = value; }));
  })] });
  assert.match((await h.next('error')).text, /model unavailable/);
  assert.deepEqual(await h.message(), [[], 'NotFound', 'NotFound', ['echo']]);
  await h.stop(/Error: model unavailable/g);
});

function guarded(context) {
  let account = 'First account', counts = 0, requests = 0;
  const change = new v.EventEmitter();
  const registration = v.lm.registerLanguageModelChatProvider('offline', {
    onDidChangeLanguageModelChatInformation: change.event,
    provideLanguageModelChatInformation() {
      return ['one', 'two', 'open'].map(id => ({
        id, name: id, capabilities: {}, version: '1',
        requiresAuthorization: id === 'open' ? undefined : { label: account },
      }));
    },
    provideTokenCount(_, value, token) {
      counts++;
      const plain = typeof value === 'string';
      if ((plain ? value : value.content[0].value) !== 'pause') return 5;
      v.window.showInformationMessage(JSON.stringify(plain ? 'string' : 'message'));
      return new Promise(() => token.onCancellationRequested(() => v.window.showInformationMessage('"stopped"')));
    },
    provideLanguageModelChatResponse(info, _messages, _options, progress) {
      requests++;
      progress.report(new v.LanguageModelTextPart(info.id));
    },
  });
  context.subscriptions.push(registration, change,
    v.commands.registerCommand('fixture.log', () => [counts, requests]),
    v.commands.registerCommand('fixture.drop', () => registration.dispose()),
    v.commands.registerCommand('fixture.switch', () => { account = 'Another account'; change.fire(); }),
    v.commands.registerCommand('fixture.owner', async () => {
      const [chat] = await v.lm.selectChatModels({ vendor: 'offline' });
      return context.languageModelAccessInformation.canSendRequest(chat);
    }));
}

const guardedProviders = p => [
  fixture(p, 'guarded', { languageModelChatProviders: [provider] }, guarded, { enabledApiProposals: ['chatProvider'] }),
  fixture(p, 'other', { commands: [{ command: 'fixture.other', title: 'Check access' }] }, context => {
    context.subscriptions.push(v.commands.registerCommand('fixture.other', async () => {
      const [chat] = await v.lm.selectChatModels({ vendor: 'offline' });
      return context.languageModelAccessInformation.canSendRequest(chat) === undefined;
    }));
  }),
];

test('model permission is silent on selection and scoped to the requester, model and provider account', async t => {
  const h = await run(t, async (v, context) => {
    const [one, two, open] = await v.lm.selectChatModels();
    const info = context.languageModelAccessInformation;
    const states = () => [one, two, open].map(model => info.canSendRequest(model));
    const before = states();
    const owner = await v.commands.executeCommand('fixture.owner');
    const events = [];
    const listener = info.onDidChange(() => events.push(info.canSendRequest(one)));
    const request = () => one.sendRequest([v.LanguageModelChatMessage.User('private input')],
      { justification: 'Explain this selection' });
    const response = await request();
    const reply = await Array.fromAsync(response.text);
    const after = states();
    const other = await v.commands.executeCommand('fixture.other');
    const tokens = await one.countTokens('private input');
    await v.commands.executeCommand('fixture.switch');
    await v.lm.selectChatModels();
    const reset = states();
    listener.dispose();
    try { await request(); } catch (e) {
      return [before, owner, reply, after, other, tokens, events, reset, e.code, await v.commands.executeCommand('fixture.log')];
    }
  }, { providers: guardedProviders });
  const modal = await h.next('modalMessage');
  assert.match(modal.text, /local\.consumer/);
  for (const text of ['local.guarded', 'offline/one', 'First account', 'Explain this selection']) assert.ok(modal.detail.includes(text));
  assert.ok(!modal.detail.includes('private input'));
  assert.deepEqual(modal.buttons.map(b => b.label), ['Cancel', 'Deny for Session', 'Allow for Session']);
  assert.deepEqual(modal.buttons.map(b => b.isCloseAffordance), [true, false, false]);
  h.result(modal, 2);
  const second = await h.next('modalMessage');
  assert.match(second.detail, /Another account/);
  h.result(second, 0);
  const initial = [null, null, true];
  assert.deepEqual(await h.message(), [initial, true, ['one'], [true, null, true], true, 5, [true, null], initial, 'NoPermissions', [1, 1]]);
  await h.stop();
});

test('switching accounts stops both string and rich counts and requires independent reapproval', async t => {
  const h = await run(t, async v => {
    const [one] = await v.lm.selectChatModels();
    const counts = await Promise.all(['pause', v.LanguageModelChatMessage.User('pause')].map(input =>
      one.countTokens(input).catch(error => error.name)));
    return [...counts, await one.countTokens('next').catch(error => error.code), await v.commands.executeCommand('fixture.log')];
  }, { providers: guardedProviders });
  h.result(await h.next('modalMessage'), 2);
  assert.deepEqual([await h.message(), await h.message()].sort(), ['message', 'string']);
  h.command('fixture.switch');
  const modal = await h.next('modalMessage');
  assert.match(modal.detail, /Another account/);
  h.result(modal, 1);
  const replies = [await h.message(), await h.message(), await h.message()];
  assert.equal(replies.filter(result => result === 'stopped').length, 2);
  assert.deepEqual(replies.find(Array.isArray), ['Canceled', 'Canceled', 'NoPermissions', [2, 0]]);
  await h.stop();
});

test('denial prevents counts and prompts from reaching the provider and only notifies once', async t => {
  const h = await run(t, async (v, context) => {
    const [one] = await v.lm.selectChatModels();
    const info = context.languageModelAccessInformation;
    let changes = 0;
    const listener = info.onDidChange(() => changes++);
    const failed = async promise => promise.catch(e => e.code);
    const results = await Promise.all([failed(one.countTokens('a')), failed(one.countTokens('b'))]);
    results.push(await failed(one.sendRequest([v.LanguageModelChatMessage.User('secret')])));
    listener.dispose();
    return [results, info.canSendRequest(one), changes, await v.commands.executeCommand('fixture.log')];
  }, { providers: guardedProviders });
  h.result(await h.next('modalMessage'), 1);
  assert.deepEqual(await h.message(), [Array(3).fill('NoPermissions'), false, 1, [0, 0]]);
  await h.stop();
});

test('cancelling during approval drops the late reply and a later request asks again', async t => {
  const h = await run(t, async (v, context) => {
    const [one] = await v.lm.selectChatModels();
    const source = new v.CancellationTokenSource();
    const stop = v.commands.registerCommand('fixture.cancel', () => source.cancel());
    try { await one.sendRequest([v.LanguageModelChatMessage.User('cancelled')], {}, source.token); }
    catch (e) { await v.window.showInformationMessage(JSON.stringify(e.name)); }
    finally { stop.dispose(); source.dispose(); }
    try { await one.countTokens('next'); }
    catch (e) { return [e.code, context.languageModelAccessInformation.canSendRequest(one), await v.commands.executeCommand('fixture.log')]; }
  }, { providers: guardedProviders });
  const stale = await h.next('modalMessage');
  h.command('fixture.cancel');
  assert.equal(await h.message(), 'Canceled');
  h.result(stale, 2);
  h.result(await h.next('modalMessage'), undefined, false);
  assert.deepEqual(await h.message(), ['NoPermissions', null, [0, 0]]);
  await h.stop();
});

test('removing the provider while consent is pending invalidates both the prompt and model', async t => {
  const h = await run(t, async (v, context) => {
    const [one] = await v.lm.selectChatModels();
    try { await one.countTokens('drop'); }
    catch (e) { return [e.name, context.languageModelAccessInformation.canSendRequest(one), await v.commands.executeCommand('fixture.log')]; }
  }, { providers: guardedProviders });
  const stale = await h.next('modalMessage');
  h.command('fixture.drop');
  assert.deepEqual(await h.message(), ['Canceled', null, [0, 0]]);
  h.result(stale, 2);
  await h.stop();
});
