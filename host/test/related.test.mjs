import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const command = 'workbench.action.searchSettingsAndCommandsWithProvider';
const provider = 'test.recommendations';

async function setup(t) {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'test', name: 'caller', version: '1.0.0', engines: { vscode: '^1.150.0' }, main: './caller.cjs',
    activationEvents: ['onCommand:test.caller'], enabledApiProposals: ['aiRelatedInformation'],
  }));
  writeFileSync(join(p.dir, 'caller.cjs'), `
    const v = require('vscode');
    const say = value => v.window.showInformationMessage(JSON.stringify(value));
    let source;
    exports.activate = () => v.commands.registerCommand('test.caller', async (op, types) => {
      if (op === 'cancel') return source.cancel();
      if (op === 'register') {
        v.ai.registerRelatedInformationProvider(v.RelatedInformationType.SettingInformation, {
          provideRelatedInformation() { return [{ type: 4, setting: 'files.encoding', weight: 2 }]; },
        });
        return say('ready');
      }
      const request = source = new v.CancellationTokenSource();
      if (op === 'pre-cancel') source.cancel();
      try {
        const result = await v.ai.getRelatedInformation('private-input', types ?? [2, 4], request.token);
        say(result);
      } catch (error) { say({ error: error.message }); }
      finally { request.dispose(); }
    });
  `);
  const h = await launch(t, p, p.dir, 'test/related-fixture');
  const run = (id, ...args) => h.send({ type: 'command', id, args });
  const caller = (...args) => run('test.caller', ...args);
  const providers = (...args) => run('test.providers', ...args);
  const mode = async name => { providers('mode', name); assert.equal(await h.message(), 'done'); };
  const calls = async () => { providers('calls'); return h.message(); };
  const consent = async (requester = 'test.caller', owner = provider) => {
    const question = await h.next('modalMessage');
    assert.match(question.detail, /external service/);
    assert.ok(question.detail.includes('Provider ' + owner));
    assert.ok(question.detail.includes('Requested by ' + requester));
    assert.doesNotMatch(question.detail, /private-input/);
    return question;
  };
  const answer = (prompt, label = 'Allow Once') => h.result(prompt, prompt.buttons.find(b => b.label === label).handle);
  const start = async (kind = 'Settings search') => {
    run(command, { text: 'unapproved', provider });
    const picker = await h.next('pick');
    const choice = picker.items.find(row => row.label === provider && row.description === kind);
    assert.ok(choice);
    h.result(picker, choice.handle);
    const input = await h.next('pick');
    assert.equal(input.items, undefined);
    h.result(input, 'private-input');
    answer(await consent('Search Settings and Commands with Extension'));
  };
  const stop = async () => assert.doesNotMatch(await h.stop(), /private-(?:input|output|provider)/);
  return { h, caller, providers, mode, calls, consent, answer, start, stop };
}

test('extension callers receive only approved related command and setting results', async t => {
  const { h, mode, caller, calls, consent, answer, stop } = await setup(t);
  await mode('normal');
  caller('query');
  answer(await consent(), 'Cancel');
  assert.equal((await h.message()).error, 'Canceled');
  assert.deepEqual(await calls(), []);
  caller('query', [2, 4, 2]);
  answer(await consent(), 'Preview Text');
  const preview = await h.next('modalMessage');
  assert.match(preview.detail, /private-input/);
  assert.deepEqual(await calls(), []);
  answer(preview);
  assert.deepEqual(await h.message(), [
    { type: 2, weight: 1, command: 'test.neverRun' },
    { type: 2, weight: 2, command: 'workbench.action.openSettings' },
    { type: 4, weight: 3, setting: 'files.autoSave' },
  ]);
  assert.deepEqual(await calls(), [{ name: 'commands', expected: true }, { name: 'settings', expected: true }]);
  caller('register');
  assert.equal(await h.message(), 'ready');
  for (const allow of [false, true]) {
    caller('query', [4]);
    answer(await consent());
    assert.deepEqual(await calls(), []);
    answer(await consent('test.caller', 'test.caller'), allow ? 'Allow Once' : 'Cancel');
    if (allow) assert.deepEqual((await h.message()).map(item => item.setting), ['files.autoSave', 'files.encoding']);
    else assert.equal((await h.message()).error, 'Canceled');
    assert.equal((await calls()).length, allow ? 1 : 0);
  }
  await stop();
});

test('native search combines ranked and embedded results and reveals only an explicit choice', async t => {
  const { h, start, calls, stop } = await setup(t);
  assert(h.ready.builtinCommands.some(row => row.id === command));
  await start();
  const picker = await h.next('pick');
  assert.deepEqual(picker.items.map(row => row.label), [
    'editor.fontSize', 'editor.tabSize', 'files.autoSave', 'workbench.editor.enablePreview', 'files.encoding',
  ]);
  assert.deepEqual(await calls(), [{ name: 'search', expected: true, options: { limit: 5, embeddingsOnly: false } }]);
  assert(!h.pendingTypes().includes('revealRelated'));
  h.result(picker, 1);
  assert.deepEqual(await h.next('revealRelated'), { type: 'revealRelated', setting: true, key: 'editor.tabSize' });

  await start('Related commands');
  const commands = await h.next('pick');
  assert.deepEqual(commands.items.map(row => row.label), ['workbench.action.openSettings', 'test.neverRun']);
  h.result(commands, 1);
  assert.deepEqual(await h.next('revealRelated'), { type: 'revealRelated', setting: false, key: 'test.neverRun' });
  await start('Related settings');
  const settings = await h.next('pick');
  assert.deepEqual(settings.items.map(row => row.label), ['files.autoSave']);
  h.result(settings, null, false);
  assert.deepEqual((await calls()).map(item => item.name), ['commands', 'settings']);
  assert(!h.pendingTypes().includes('revealRelated'));
  await stop();
});

test('extension cancellation propagates before consent and to a running provider', async t => {
  const { h, mode, caller, calls, consent, answer, stop } = await setup(t);
  await mode('block');
  caller('pre-cancel', [2]);
  assert.equal((await h.message()).error, 'Canceled');
  assert(!h.pendingTypes().includes('modalMessage'));
  caller('query', [2]);
  const old = await consent();
  caller('cancel');
  assert.equal((await h.message()).error, 'Canceled');
  answer(old);
  assert.deepEqual(await calls(), []);
  caller('query', [2]);
  answer(await consent());
  assert.equal(await h.message(), 'running');
  caller('cancel');
  assert.deepEqual(new Set([await h.message(), await h.message()]), new Set(['cancelled by host', { error: 'Canceled' }]));
  assert.equal((await h.next('progress')).cancellable, true);
  assert.equal((await h.next('progress')).done, true);
  await stop();
});

test('native progress, cancellation and disposal stop the exact settings search registration', async t => {
  const { h, mode, providers, start, caller, answer, consent, calls, stop } = await setup(t);
  await mode('block');
  await start();
  assert.equal(await h.message(), 'running');
  const progress = await h.next('progress');
  assert.equal(progress.cancellable, true);
  h.send({ type: 'cancelProgress', id: progress.id });
  assert.equal(await h.message(), 'cancelled by host');
  const end = await h.next('progress');
  assert.ok(end.done && end.id === progress.id);

  await start();
  assert.equal(await h.message(), 'running');
  providers('replace');
  assert.deepEqual(new Set([await h.message(), await h.message()]), new Set(['done', 'cancelled by host']));
  assert.equal((await calls()).length, 2);
  caller('query', [4]);
  const old = await consent();
  providers('dispose');
  assert.deepEqual(new Set([await h.message(), await h.message()]), new Set(['done', { error: 'Canceled' }]));
  answer(old);
  caller('query');
  assert.match((await h.message()).error, /No related information providers/);
  assert.deepEqual(await calls(), []);
  assert(!h.pendingTypes().includes('revealRelated'));
  await stop();
});

test('same-query stale reports, provider cancellation and stale result picks are discarded', async t => {
  const { h, start, mode, providers, calls, stop } = await setup(t);
  for (const name of ['first', 'repeat']) {
    await mode(name);
    await start();
    const picker = await h.next('pick');
    assert.equal(picker.items[0].label, 'editor.tabSize');
    assert(!picker.items.some(item => ['stale.value', 'wrong.query'].includes(item.label)));
    if (name === 'first') h.result(picker, null, false);
    else {
      providers('replace');
      assert.equal((await h.next('dismissPick')).requestId, picker.requestId);
      assert.equal(await h.message(), 'done');
      h.result(picker, 0);
    }
    await h.next('progress');
    assert.equal((await h.next('progress')).done, true);
  }
  await mode('cancel');
  await start();
  await h.next('progress');
  assert.equal((await h.next('progress')).done, true);
  assert.equal((await calls()).length, 3);
  assert(!h.pendingTypes().some(type => ['pick', 'revealRelated'].includes(type)));
  await stop();
});

test('provider errors do not disclose query text or private exception details', async t => {
  const { h, start, mode, caller, consent, answer, stop } = await setup(t);
  await mode('throw');
  caller('query');
  answer(await consent());
  assert.deepEqual(await h.message(), []);
  await start();
  const failure = await h.next('message');
  assert.doesNotMatch(failure.text, /private-/);
  assert.match(failure.text, /could not complete/);
  await stop();
});
