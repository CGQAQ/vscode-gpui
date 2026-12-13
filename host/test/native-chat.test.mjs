import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const example = resolve('../examples/offline-chat/provider');

function chat(h, op, options) {
  h.send({ type: 'chat', op, ...options });
}

async function discover(h) {
  chat(h, 'models');
  return h.next('chatModels');
}

function ask(h, id, prompt, session = 1, model = 'local/echo') {
  chat(h, 'send', { session, model, id, prompt });
}

async function success(h, id, session = 1) {
  assert.deepEqual(await h.next('chatDone'), { type: 'chatDone', session, id });
}

test('the bundled example streams direct replies and compares only messages from that chat', async t => {
  const h = await launch(t, project(t), example);
  const model = 'gpui-text/counter';
  assert.deepEqual((await discover(h)).models, [{
    id: model, name: 'Offline Text Counter', vendor: 'gpui-text', extensionId: 'code-gpui.offline-text', version: '1',
  }]);
  const send = async (id, session, extra) => {
    const prompt = extra ? 'Hello world again' : 'Hello world';
    ask(h, id, prompt, session, model);
    let text = '';
    for (let i = 0; i < (extra ? 3 : 2); i++) {
      const chunk = await h.next('chatProgress');
      assert.equal(chunk.session, session);
      assert.equal(chunk.id, id);
      text += chunk.text;
    }
    await success(h, id, session);
    assert.equal(text, extra ? '3 words · 17 characters · 1 line\n\n1 more word than before.' : '2 words · 11 characters · 1 line');
  };
  chat(h, 'send', { session: 1, id: 1, model, prompt: 'hello', attachments: [{ path: example }] });
  assert.match((await h.next('chatDone')).error, /participant/);
  await send(1, 1, false);
  await send(1, 2, false);
  await send(2, 1, true);
  chat(h, 'clear', { session: 1 });
  await send(3, 1, false);
  await h.stop();
});

test('disabled models are unavailable and direct chat never falls back to an arbitrary provider', async t => {
  const p = project(t);
  p.env = { CODE_GPUI_DISABLED_EXTENSIONS: '["code-gpui.offline-text"]' };
  const h = await launch(t, p, example);
  assert.deepEqual((await discover(h)).models, []);
  ask(h, 1, 'hello', 1, 'gpui-text/counter');
  assert.match((await h.next('chatDone')).error, /no longer available/);
  await h.stop();
});

function provider(context) {
  const changes = new v.EventEmitter();
  const calls = [];
  let version = '1', account = 'Test account', release;
  const registration = v.lm.registerLanguageModelChatProvider('local', {
    onDidChangeLanguageModelChatInformation: changes.event,
    provideLanguageModelChatInformation() {
      return [
        { id: 'echo', name: 'Echo ' + version, version, maxInputTokens: 30 },
        { id: 'guard', requiresAuthorization: { label: account }, maxInputTokens: 40 },
        { id: 'hidden', isUserSelectable: false },
        { id: 'target', targetChatSessionType: 'remote' },
      ].map(m => ({ ...m, capabilities: {} }));
    },
    provideTokenCount(_, text) {
      calls.push(['count', text]);
      return text.length;
    },
    async provideLanguageModelChatResponse(_, messages, options, progress, token) {
      const prompt = messages.at(-1).content[0].value;
      const history = messages.map(m => [v.LanguageModelChatMessageRole[m.role], m.content[0].value]);
      calls.push(['request', options.requestInitiator, history]);
      if (prompt === 'fail') throw v.LanguageModelError.RateLimited('try later', 100);
      if (prompt === 'tool') return progress.report(new v.LanguageModelToolCallPart('id', 'test', {}));
      if (prompt === 'large') return progress.report(new v.LanguageModelTextPart('a'.repeat(262145)));
      if (prompt === 'private') {
        const audience = v.LanguageModelPartAudience;
        progress.report(new v.LanguageModelTextPart2('hidden', [audience.Assistant]));
        progress.report(new v.LanguageModelTextPart2('internal', [audience.Extension]));
        progress.report(new v.LanguageModelDataPart(new Uint8Array([0xff]), 'application/octet-stream'));
        return progress.report(new v.LanguageModelTextPart2('private', [audience.User]));
      }
      progress.report(new v.LanguageModelTextPart(prompt));
      if (prompt === 'pause') {
        await new Promise(resolve => {
          release = resolve;
          token.onCancellationRequested(() => v.window.showInformationMessage('"cancelled"'));
        });
        progress.report(new v.LanguageModelTextPart('late'));
      }
    },
  });
  context.subscriptions.push(registration, changes,
    v.commands.registerCommand('fixture.version', () => { version = '2'; changes.fire(); }),
    v.commands.registerCommand('fixture.switch', () => { account = 'Other account'; changes.fire(); }),
    v.commands.registerCommand('fixture.calls', () => v.window.showInformationMessage(JSON.stringify(calls))),
    v.commands.registerCommand('fixture.release', () => release()),
    v.commands.registerCommand('fixture.drop', () => registration.dispose()));
}

async function setup(t) {
  const p = project(t);
  const dir = join(p.dir, 'vendor');
  mkdirSync(dir);
  writeFileSync(join(dir, 'package.json'), JSON.stringify({
    publisher: 'fixture', name: 'provider', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'extension.cjs', enabledApiProposals: ['chatProvider', 'languageModelToolResultAudience'],
    contributes: { languageModelChatProviders: [{ vendor: 'local', displayName: 'Local' }] },
  }));
  writeFileSync(join(dir, 'extension.cjs'), "const v = require('vscode'); exports.activate = " + provider.toString());
  const h = await launch(t, p, dir);
  assert.deepEqual((await discover(h)).models.map(m => m.id), ['local/echo', 'local/guard']);
  return h;
}

async function calls(h) {
  h.command('fixture.calls');
  return h.message();
}

test('direct chat rejects tool references before authorizing or contacting a model', async t => {
  const h = await setup(t);
  for (const toolReferences of [null, {}, [{ id: 'demo_echo', extensionId: 'local.tools' }]]) {
    chat(h, 'send', { session: 1, id: 1, model: 'local/guard', prompt: '#echo', toolReferences });
    assert.match((await h.next('chatDone')).error, /participant.*tool references/);
  }
  assert.deepEqual(await calls(h), []);
  chat(h, 'send', { session: 1, id: 1, model: 'local/echo', prompt: '#echo', toolReferences: [] });
  assert.equal((await h.next('chatProgress')).text, '#echo');
  await success(h, 1);
  await h.stop();
});

test('native chat filters hidden and targeted models, updates versions and drops old history', async t => {
  const h = await setup(t);
  for (const name of ['hidden', 'target']) {
    ask(h, 1, 'secret', 1, 'local/' + name);
    assert.match((await h.next('chatDone')).error, /no longer available/);
  }
  ask(h, 1, 'a');
  await success(h, 1);
  ask(h, 2, 'b', 1, 'local/guard');
  assert.match((await h.next('chatDone')).error, /new chat/);
  h.command('fixture.version');
  assert.equal((await h.next('chatModels')).models[0].name, 'Echo 2');
  ask(h, 3, 'must not be sent');
  assert.match((await h.next('chatDone')).error, /model or account changed/);
  ask(h, 4, 'c', 2);
  await success(h, 4, 2);
  assert.deepEqual((await calls(h)).at(-1), ['request', 'code-gpui.chat', [['User', 'c']]]);
  h.command('fixture.drop');
  assert.deepEqual((await h.next('chatModels')).models, []);
  await h.stop();
});

test('history respects model token budgets, preserves complete turns and excludes failures', async t => {
  const h = await setup(t);
  ask(h, 1, 'previous');
  await success(h, 1);
  ask(h, 2, 'fail');
  assert.match((await h.next('chatDone')).error, /try later/);
  ask(h, 3, 'recent');
  await success(h, 3);
  ask(h, 4, 'final');
  await success(h, 4);
  ask(h, 5, 'a'.repeat(31));
  assert.match((await h.next('chatDone')).error, /token limit/);
  const requests = (await calls(h)).filter(c => c[0] === 'request');
  assert.equal(requests.length, 4);
  assert.deepEqual(requests[2][2], [['User', 'previous'], ['Assistant', 'previous'], ['User', 'recent']]);
  assert.deepEqual(requests[3][2], [['User', 'recent'], ['Assistant', 'recent'], ['User', 'final']]);
  await h.stop();
});

test('a guarded native request asks before token counting and stale permission replies are ignored', async t => {
  const h = await setup(t);
  ask(h, 1, 'sensitive', 1, 'local/guard');
  const stale = await h.next('modalMessage');
  assert.match(stale.text, /code-gpui\.chat/);
  assert.ok(!JSON.stringify(stale).includes('sensitive'));
  chat(h, 'cancel', { session: 1, id: 1 });
  assert.equal((await h.next('chatDone')).cancelled, true);
  h.result(stale, 2);
  ask(h, 2, 'sensitive', 1, 'local/guard');
  h.result(await h.next('modalMessage'), 0);
  assert.match((await h.next('chatDone')).error, /Permission/);
  assert.deepEqual(await calls(h), []);
  ask(h, 3, 'shared', 1, 'local/guard');
  h.result(await h.next('modalMessage'), 2);
  await success(h, 3);
  assert.deepEqual(await calls(h), [['count', 'shared'], ['request', 'code-gpui.chat', [['User', 'shared']]]]);
  await h.stop();
});

test('cancel reaches a streaming provider, rejects late chunks and leaves the next request independent', async t => {
  const h = await setup(t);
  ask(h, 1, 'pause');
  assert.equal((await h.next('chatProgress')).text, 'pause');
  chat(h, 'cancel', { session: 2, id: 1 });
  chat(h, 'cancel', { session: 1, id: 0 });
  chat(h, 'cancel', { session: 1, id: 1 });
  assert.deepEqual(await h.next('chatDone'), { type: 'chatDone', session: 1, id: 1, cancelled: true });
  assert.equal(await h.message(), 'cancelled');
  h.command('fixture.release');
  ask(h, 1, 'stale');
  ask(h, 2, 'private');
  assert.equal((await h.next('chatProgress')).text, 'private');
  await success(h, 2);
  assert.deepEqual((await calls(h)).at(-1)[2], [['User', 'private']]);
  await h.stop();
});

test('the transcript and the next model request receive only text intended for each audience', async t => {
  const h = await setup(t);
  ask(h, 1, 'private');
  assert.equal((await h.next('chatProgress')).text, 'private');
  await success(h, 1);
  ask(h, 2, 'more');
  assert.equal((await h.next('chatProgress')).text, 'more');
  await success(h, 2);
  assert.deepEqual((await calls(h)).at(-1)[2], [['User', 'private'], ['Assistant', 'hidden'], ['User', 'more']]);
  await h.stop();
});

test('an account change cancels live responses and requires both a new chat and fresh consent', async t => {
  const h = await setup(t);
  ask(h, 1, 'pause', 1, 'local/guard');
  h.result(await h.next('modalMessage'), 2);
  assert.equal((await h.next('chatProgress')).text, 'pause');
  h.command('fixture.switch');
  assert.match((await h.next('chatDone')).error, /model or account changed/);
  assert.equal(await h.message(), 'cancelled');
  h.command('fixture.release');
  ask(h, 2, 'old prompt', 1, 'local/guard');
  assert.match((await h.next('chatDone')).error, /model or account changed/);
  ask(h, 3, 'fresh', 2, 'local/guard');
  const prompt = await h.next('modalMessage');
  assert.match(prompt.detail, /Other account/);
  h.result(prompt, 2);
  assert.equal((await h.next('chatProgress')).text, 'fresh');
  await success(h, 3, 2);
  const log = await calls(h);
  assert.deepEqual(log.at(-1)[2], [['User', 'fresh']]);
  assert.ok(!JSON.stringify(log).includes('old prompt'));
  await h.stop();
});

test('direct chat reports unsupported tool calls and rejects oversized inputs and responses', async t => {
  const h = await setup(t);
  ask(h, 1, 'tool');
  assert.match((await h.next('chatDone')).error, /tool calls/);
  ask(h, 2, 'a'.repeat(65537));
  assert.match((await h.next('chatDone')).error, /prompt exceeds/);
  ask(h, 3, 'large');
  assert.match((await h.next('chatDone')).error, /response exceeded/);
  assert.deepEqual((await calls(h)).at(-1)[2], [['User', 'large']]);
  await h.stop();
});
