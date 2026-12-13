import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const compare = 'workbench.action.compareTextEmbeddings';
async function setup(t) {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'test', name: 'caller', version: '1.0.0', engines: { vscode: '^1.100.0' },
    main: './caller.cjs', enabledApiProposals: ['embeddings', 'aiRelatedInformation'],
    activationEvents: ['onCommand:test.caller'],
  }));
  writeFileSync(join(p.dir, 'caller.cjs'), `
    const v = require('vscode');
    const say = value => v.window.showInformationMessage(JSON.stringify(value));
    let source;
    exports.activate = () => v.commands.registerCommand('test.caller', async (op, input, model) => {
      if (op === 'watch') {
        v.lm.onDidChangeEmbeddingModels(() => say(v.lm.embeddingModels));
        return say(v.lm.embeddingModels);
      }
      if (op === 'cancel') { source.cancel(); return; }
      if (op === 'other') {
        v.ai.registerEmbeddingVectorProvider('legacy.model', {
          provideEmbeddingVector() { say('unexpected provider'); return [[1], [1]]; },
        });
        return say(v.lm.embeddingModels);
      }
      const request = source = new v.CancellationTokenSource();
      if (op === 'pre-cancel') request.cancel();
      try {
        const result = await v.lm.computeEmbeddings(model ?? 'example.model', input, request.token);
        return say(result);
      } catch (e) { return say({ error: e.message }); }
      finally { request.dispose(); }
    });
  `);
  const h = await launch(t, p, p.dir, 'test/embeddings-fixture');
  const caller = (...args) => h.send({ type: 'command', id: 'test.caller', args });
  const provider = (...args) => h.send({ type: 'command', id: 'test.provider', args });
  const mode = async name => {
    provider('mode', name);
    assert.equal(await h.message(), 'done');
  };
  const allow = async (model = 'example.model', requester = 'test.caller') => {
    const consent = await h.next('modalMessage');
    assert.ok(consent.detail.includes(model) && consent.detail.includes(requester));
    assert.match(consent.detail, /Provider test\.vectors/);
    assert.doesNotMatch(consent.detail, /private-input/);
    h.result(consent, consent.buttons.find(b => b.label === 'Allow Once').handle);
  };
  const stop = async () => assert.doesNotMatch(await h.stop(), /private-(?:input|output|provider)/);
  return { h, caller, provider, mode, allow, stop };
}

test('model events, single and batch embeddings, duplicate registration and disposal use the real API', async t => {
  const { h, caller, provider, allow, stop } = await setup(t);
  caller('watch');
  assert.deepEqual(await h.message(), []);
  provider('init');
  assert.deepEqual(new Set([await h.message(), await h.message()]), new Set(['done', ['example.model']]));
  provider('duplicate');
  assert.match(await h.message(), /already registered/);
  provider('invalid');
  assert.match(await h.message(), /Invalid embedding model/);
  caller('request', 'first');
  await allow();
  assert.deepEqual(await h.message(), { values: [3, 4] });
  caller('request', ['first', 'private-input']);
  await allow();
  assert.deepEqual(await h.message(), [{ values: [3, 4] }, { values: [0, 1] }]);
  caller('request', []);
  assert.deepEqual(await h.message(), []);
  provider('calls');
  assert.deepEqual(await h.message(), [['embeddings', 1], ['embeddings', 2]]);
  provider('dispose');
  assert.deepEqual(new Set([await h.message(), await h.message()]), new Set(['done', []]));
  caller('request', 'unavailable');
  assert.match((await h.message()).error, /No embeddings provider/);
  await stop();
});

test('refusal, pre-cancellation, superseded consent and malformed inputs do not share text', async t => {
  const { h, caller, provider, mode, stop } = await setup(t);
  await mode('normal');
  caller('request', 'private-input');
  const deny = await h.next('modalMessage');
  assert.match(deny.detail, /1 text \(13 bytes\)/);
  h.result(deny, undefined, false);
  assert.equal((await h.message()).error, 'Canceled');
  caller('pre-cancel', 'private-input');
  assert.equal((await h.message()).error, 'Canceled');
  caller('request', ['private-input', 1]);
  assert.match((await h.message()).error, /Expected text/);
  caller('request', Array(257).fill('text'));
  assert.match((await h.message()).error, /256/);
  caller('request', 'private-input');
  const stale = await h.next('modalMessage');
  provider('replace');
  assert.deepEqual(new Set([await h.message(), await h.message()]), new Set(['done', { error: 'Canceled' }]));
  h.result(stale, 1);
  provider('calls');
  assert.deepEqual(await h.message(), []);
  assert.ok(!h.pendingTypes().includes('modalMessage'));
  await stop();
});

test('cancellation and disposal reach the provider and discard replies after re-registration', async t => {
  const { h, caller, provider, mode, allow, stop } = await setup(t);
  await mode('blocked');
  for (const dispose of [false, true]) {
    caller('request', 'first');
    await allow();
    assert.equal(await h.message(), 'running');
    if (dispose) provider('replace');
    else caller('cancel');
    const events = [await h.message(), await h.message()];
    if (dispose) events.push(await h.message());
    const expected = ['cancelled by host', { error: 'Canceled' }];
    if (dispose) expected.push('done');
    assert.deepEqual(new Set(events), new Set(expected));
  }
  await mode('normal');
  caller('request', 'first');
  await allow();
  assert.deepEqual(await h.message(), { values: [3, 4] });
  await stop();
});

test('mismatched, non-finite and failed provider output is rejected without leaking exceptions', async t => {
  const { h, mode, caller, allow, stop } = await setup(t);
  for (const name of ['count', 'dimension', 'nonfinite', 'oversized', 'missing', 'throw']) {
    await mode(name);
    caller('request', ['first', 'private-input']);
    await allow();
    assert.match((await h.message()).error, /failed or returned invalid vectors/);
  }
  await stop();
});

test('native comparison activates providers, sends only to the chosen registration and reports cosine similarity', async t => {
  const { h, caller, provider, mode, allow, stop } = await setup(t);
  assert.ok(h.ready.builtinCommands.find(c => c.id === compare));
  assert.equal((await h.next('menus')).palette[compare], 0xffffffff);
  async function request(model) {
    h.command(compare);
    const picker = await h.next('pick');
    const chosen = picker.items.find(item => item.description === 'test.vectors' && item.label === model);
    h.result(picker, chosen.handle);
    h.result(await h.next('pick'), 'first');
    h.result(await h.next('pick'), 'second');
    await allow(model, 'Compare Text Embeddings');
  }
  await request('example.model');
  assert.match((await h.next('message')).text, /0.8000/);
  caller('other');
  assert.deepEqual(await h.message(), ['example.model']);
  await request('legacy.model');
  assert.match((await h.next('message')).text, /-1.0000/);
  provider('calls');
  assert.deepEqual(await h.message(), [['embeddings', 2], ['vector', 2]]);
  await mode('zero');
  await request('legacy.model');
  assert.match((await h.next('message')).text, /zero-length/);
  await mode('blocked');
  await request('legacy.model');
  assert.equal(await h.message(), 'running');
  provider('dispose');
  assert.deepEqual(new Set([await h.message(), await h.message()]), new Set(['done', 'cancelled by host']));
  await stop();
});

test('text preview is local and native progress cancels the exact approved provider request', async t => {
  const { h, provider, caller, mode, stop } = await setup(t);
  await mode('blocked');
  caller('request', 'private-input');
  const consent = await h.next('modalMessage');
  assert.doesNotMatch(consent.detail, /private-input/);
  h.result(consent, consent.buttons.find(b => b.label === 'Preview Text').handle);
  const preview = await h.next('modalMessage');
  assert.match(preview.detail, /private-input/);
  provider('calls');
  assert.deepEqual(await h.message(), []);
  h.result(preview, preview.buttons.find(b => b.label === 'Allow Once').handle);
  assert.equal(await h.message(), 'running');
  const progress = await h.next('progress');
  assert.match(progress.title, /test.vectors/);
  assert.equal(progress.cancellable, true);
  h.send({ type: 'cancelProgress', id: progress.id });
  assert.deepEqual(new Set([await h.message(), await h.message()]), new Set(['cancelled by host', { error: 'Canceled' }]));
  const end = await h.next('progress');
  assert.ok(end.done && end.id === progress.id);
  await stop();
});

test('a queued request can be cancelled while an unrelated approval remains open', async t => {
  const { h, caller, provider, mode, stop } = await setup(t);
  await mode('normal');
  caller('request', 'first');
  const first = await h.next('modalMessage');
  caller('request', 'private-input');
  provider('calls');
  assert.deepEqual(await h.message(), []);
  caller('cancel');
  assert.deepEqual(await h.message(), { error: 'Canceled' });
  h.result(first, 1);
  assert.deepEqual(await h.message(), { values: [3, 4] });
  provider('calls');
  assert.deepEqual(await h.message(), [['embeddings', 1]]);
  assert.ok(!h.pendingTypes().includes('modalMessage'));
  await stop();
});
