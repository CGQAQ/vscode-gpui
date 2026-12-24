import assert from 'node:assert/strict';
import test from 'node:test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const position = (line, character) => ({ line, character });
const hint = (line, character, label) => ({ position: position(line, character), label, paddingLeft: true });

async function setup(t, { name = 'main.inline', text = '😀 meta owner alias Owner\r\neval echo missing eval\r\n', settings = {}, ...options } = {}) {
  const p = project(t);
  const path = join(p.root, name);
  const doc = { type: 'document', active: true, path, text, version: 1, languageId: 'plaintext',
    explicitLanguage: true, activePosition: position(0, 0) };
  writeFileSync(path, text);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  writeFileSync(join(p.root, '.vscode/launch.json'), JSON.stringify({ configurations: [{
    name: 'Inline', type: 'threaded', request: 'launch', cancel: true, inline: true, cursor: path, ...options,
  }] }));
  const h = await launch(t, p, resolve('test/thread-debug'), resolve('test/inline-debug-fixture'));
  const command = (id, ...args) => h.send({ type: 'command', id, args });
  const action = (action, data) => h.send({ type: 'debug', action, ...data });
  const until = async (kind, check = () => true) => {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === kind && check(update)) return update;
    }
  };
  const output = text => until('output', u => u.text.trim() === text);
  const refresh = async (enabled = true) => {
    for (;;) if ((await h.next('refreshInlayHints')).enabled === enabled) return;
  };
  const pause = threadId => command('threaded.event', 'stopped', { reason: 'breakpoint', threadId });
  const controls = async () => {
    h.command('threaded.inspect');
    return (await h.message()).controls;
  };
  h.send(doc);
  action('start');
  h.result(await h.next('pick'), 0);
  await until('state', u => u.status === 'running');
  pause(0);
  const { context } = await until('stack');
  await refresh();
  const lines = text.split(/\r\n?|\n/);
  let session = 0;
  const request = data => {
    h.send({ type: 'inlayHints', session: ++session, path, version: 1, debugContext: context, start: position(0, 0),
      end: position(lines.length - 1, lines.at(-1).length), ...data });
    return session;
  };
  const hints = async data => {
    const id = request(data);
    const reply = await h.next('inlayHints');
    assert.equal(reply.session, id);
    return reply.items;
  };
  return { h, doc, context, command, action, controls, pause, until, output, refresh, hints, request };
}

test('text, variables and watch evaluations combine by source column, deduplicate and retain UTF-16 locations', async t => {
  const { h, doc, hints, controls } = await setup(t);
  const lines = doc.text.split('\r\n');
  assert.deepEqual(await hints(), [
    hint(0, lines[0].length, 'v1 frame 0 at 0:1, owner = Main, OWNER = Main'),
    hint(1, lines[1].length, 'computed = Main, echo = Main'),
  ]);
  const evaluated = (await controls()).filter(c => c.command === 'evaluate');
  assert.deepEqual(evaluated.map(c => c.expression).sort(), ['computed', 'echo', 'missing']);
  assert.ok(evaluated.every(c => c.frameId === 0 && c.context === 'watch'));
  assert.deepEqual(await hints({ start: position(0, 8), end: position(0, lines[0].length) }),
    [hint(0, lines[0].length, 'owner = Main, OWNER = Main')]);
  await h.stop();
});

test('focused thread and frame own inline values, stale contexts and other editors cannot evaluate', async t => {
  const { h, doc, action, controls, pause, until, refresh, hints, context } = await setup(t, { text: 'owner meta echo' });
  action('frame', { context, id: 1 });
  const next = await until('stack', u => u.selected === 1);
  await refresh();
  assert.deepEqual(await hints(), []);
  const other = { ...doc, path: doc.path + '.inline', active: false };
  h.send(other);
  assert.deepEqual(await hints({ debugContext: next.context, path: other.path }), []);
  assert.deepEqual(await hints({ debugContext: next.context }),
    [hint(0, 15, 'owner = Main, v1 frame 1 at 0:1, echo = Main')]);
  pause(7);
  const worker = await until('stack');
  await refresh();
  assert.deepEqual(await hints({ debugContext: next.context }), []);
  assert.deepEqual(await hints({ debugContext: worker.context }),
    [hint(0, 15, 'owner = Worker, v1 frame 0 at 0:1, echo = Worker')]);
  assert.deepEqual((await controls()).filter(c => c.command === 'evaluate').map(c => c.frameId), [1, 0]);
  await h.stop();
});

test('variable lookup respects specificity and skips expensive and non-containing scopes', async t => {
  const { h, controls, hints } = await setup(t, { inlineScopes: true, text: 'owner alias' });
  assert.deepEqual(await hints(), [hint(0, 11, 'owner = Inner, OWNER = Inner')]);
  await hints();
  assert.deepEqual((await controls()).filter(c => c.command === 'variables').map(c => c.variablesReference), [31, 33]);
  await h.stop();
});

test('ordinary hints and debugger values have independent settings and share a row', async t => {
  const { h, command, refresh, hints } = await setup(t, { text: 'owner', settings: { 'debug.inlineValues': 'off' } });
  assert.deepEqual(await hints(), []);
  command('inline.hints');
  await refresh();
  // Its number changes with every answer.
  const shown = async () => (await hints()).map(({ data, ...rest }) => rest);
  const plain = { position: position(0, 0), label: 'ordinary' };
  assert.deepEqual(await shown(), [plain]);
  command('inline.setting', 'auto');
  await refresh();
  assert.deepEqual(await shown(), [plain, hint(0, 5, 'owner = Main')]);
  command('inline.dispose');
  await refresh();
  assert.deepEqual(await shown(), [plain]);
  await h.stop();
});

test('on without a matching provider uses local names through the paused line and never evaluates text', async t => {
  const { h, controls, hints, command, refresh } = await setup(t, {
    name: 'plain.txt', text: 'owner owner ownerX\nowner\n', settings: { 'editor.inlayHints.enabled': 'off' },
  });
  assert.deepEqual(await hints(), []);
  command('inline.setting', 'on');
  await refresh();
  const plain = hints();
  h.result(await h.next('syntaxTokens'), undefined, false);
  assert.deepEqual(await plain, [hint(0, 18, 'owner = Main')]);
  assert.deepEqual((await controls()).filter(c => c.command === 'evaluate'), []);
  await h.stop();
});

test('without a provider words in comments and texts have no values', async t => {
  const { h, request } = await setup(t, {
    name: 'plain.txt', text: '"owner" # owner\n', settings: { 'editor.inlayHints.enabled': 'off', 'debug.inlineValues': 'on' },
  });
  for (const [kinds, expected] of [[[2, 1], []], [[2, 0], [hint(0, 15, 'owner = Main')]], [undefined, [hint(0, 15, 'owner = Main')]]]) {
    const session = request();
    const question = await h.next('syntaxTokens');
    assert.deepEqual([question.language, question.places], ['plaintext', [position(0, 1), position(0, 10)]]);
    h.result(question, kinds);
    const reply = await h.next('inlayHints');
    assert.deepEqual([reply.session, reply.items], [session, expected]);
  }
  await h.stop();
});

test('a change event cancels an old provider and refreshes its text, including with ordinary hints off', async t => {
  const { h, command, refresh, output, request, hints } = await setup(t, {
    text: 'meta', settings: { 'editor.inlayHints.enabled': 'off' },
  });
  command('inline.delay');
  await output('Armed');
  request();
  await output('Inline provider pending');
  command('inline.change');
  await output('Inline provider cancelled');
  await refresh();
  assert.deepEqual(await hints(), [hint(0, 4, 'v2 frame 0 at 0:1')]);
  await h.stop();
});

test('edits, supersession, dismissal and resume cancel pending evaluations without leaking old answers', async t => {
  const { h, doc, action, request, output, controls, hints, command, until, refresh } = await setup(t, { text: 'wait owner' });
  for (const cause of ['dismiss', 'replace', 'edit', 'continue']) {
    const version = cause === 'continue' ? 2 : 1;
    const session = request({ version });
    await output('Evaluation pending');
    if (cause === 'dismiss') h.send({ type: 'dismissInlayHints', session });
    if (cause === 'replace') assert.deepEqual(await hints({ start: position(0, 5) }), [hint(0, 10, 'owner = Main')]);
    if (cause === 'edit') h.send({ ...doc, version: 2, text: 'wait other' });
    if (cause === 'continue') action('continue');
    await output('Evaluation cancelled');
    command('threaded.flush');
    await output('Requests flushed');
  }
  await refresh(false);
  assert.deepEqual(await hints({ version: 2 }), []);
  const events = await controls();
  assert.deepEqual(events.filter(c => c.command === 'cancel').map(c => c.requestId),
    events.filter(c => c.command === 'evaluate').map(c => c.seq));
  action('stop');
  await until('state', u => u.status === 'idle');
  await h.stop();
});

test('a rejected continue restores the paused frame and its inline values', async t => {
  const { h, action, hints, refresh } = await setup(t, { text: 'echo', rejectContinue: true });
  const result = [hint(0, 4, 'echo = Main')];
  assert.deepEqual(await hints(), result);
  action('continue');
  assert.equal((await h.next('error')).text, 'Continue rejected');
  await refresh(false);
  await refresh();
  assert.deepEqual(await hints(), result);
  await h.stop('Error: Continue rejected');
});

test('off suppresses all implicit evaluation, and invalid UTF-16 boundaries never reach a provider', async t => {
  const { h, controls, command, hints, refresh } = await setup(t, {
    text: '😀 echo', settings: { 'debug.inlineValues': 'off' },
  });
  assert.deepEqual(await hints(), []);
  command('inline.setting', 'auto');
  await refresh();
  assert.deepEqual(await hints({ start: position(0, 1) }), []);
  assert.deepEqual((await controls()).filter(c => c.command === 'evaluate'), []);
  assert.deepEqual(await hints(), [hint(0, 7, 'echo = Main')]);
  await h.stop();
});
