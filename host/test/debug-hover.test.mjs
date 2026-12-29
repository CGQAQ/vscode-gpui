import assert from 'node:assert/strict';
import test from 'node:test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

async function fixture(t, { name = 'main.demo', text = '😀 alias owner skip wrong missing wait slow', ...options } = {}) {
  const p = project(t);
  const path = join(p.root, name);
  const doc = { type: 'document', active: true, path, text, version: 1, dirty: false,
    languageId: 'plaintext', activePosition: { line: 0, character: 3 } };
  writeFileSync(path, text);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/launch.json'), JSON.stringify({ configurations: [{
    name: 'Hover', type: 'threaded', request: 'launch', hover: true, cancel: true, cursor: path, ...options,
  }] }));
  const h = await launch(t, p, resolve('test/thread-debug'));
  const action = (action, data) => h.send({ type: 'debug', action, ...data });
  const emit = (event, body) => h.send({ type: 'command', id: 'threaded.event', args: [event, body] });
  const until = async (kind, check = () => true) => {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === kind && check(update)) return update;
    }
  };
  const locals = () => until('variables', u => u.parent === 31);
  const output = text => until('output', u => u.text.trim() === text);
  const controls = async () => {
    h.command('threaded.inspect');
    return (await h.message()).controls.filter(c => ['evaluate', 'cancel'].includes(c.command));
  };
  h.send(doc);
  action('start');
  await until('state', u => u.status === 'running');
  emit('stopped', { reason: 'breakpoint', threadId: 0 });
  const { context } = await until('stack');
  await locals();
  let i = 0;
  const ask = (word, data) => {
    const id = ++i;
    h.send({ type: 'language', feature: 'hover', path, version: doc.version, id,
      position: { line: 0, character: text.indexOf(word) + 1 }, debugContext: context, ...data });
    return id;
  };
  const lookup = async (word, data) => {
    const id = ask(word, data);
    const answer = await h.next('lookup');
    assert.equal(answer.id, id);
    return answer;
  };
  return { h, action, emit, until, locals, output, controls, ask, lookup, context, doc };
}

test('hover uses the provider’s expression and UTF-16 range, selected frame and original source', async t => {
  const { h, action, until, controls, lookup, context, doc } = await fixture(t);
  const result = await lookup('alias');
  assert.equal(result.debugContext, context);
  assert.deepEqual(result.hovers[0].range, { start: { line: 0, character: 3 }, end: { line: 0, character: 8 } });
  assert.match(result.markdown, /owner: string = Main/);
  assert.equal(result.markdown.includes('Language docs'), false);
  const [first] = await controls();
  assert.deepEqual(first, {
    command: 'evaluate', seq: first.seq, expression: 'owner', frameId: 0, context: 'hover', line: 1, column: 4,
    source: { name: 'demo', path: doc.path, sourceReference: 0, adapterData: { opaque: true } },
  });
  action('frame', { id: 1, context });
  const next = await until('stack', u => u.selected === 1);
  assert.equal((await lookup('alias')).markdown, 'Language docs');
  assert.match((await lookup('owner', { debugContext: next.context })).markdown, /owner: string = Main/);
  assert.deepEqual((await controls()).map(r => r.frameId), [0, 1]);
  h.send({ type: 'command', id: 'threaded.cursorCommand', args: ['editor.debug.action.showDebugHover'] });
  await until('showHover');
  await h.stop();
});

test('provider opt-outs and bad ranges keep ordinary docs, adapter errors stay out of the console', async t => {
  const { h, action, lookup, until, controls } = await fixture(t);
  for (const word of ['skip', 'wrong', 'missing']) {
    const result = await lookup(word);
    assert.equal(result.markdown, 'Language docs');
    assert.equal(result.debugContext, undefined);
  }
  assert.equal((await lookup('alias', { debugContext: undefined })).markdown, 'Language docs');
  action('continue');
  await until('state', u => u.status === 'running');
  assert.equal((await lookup('alias')).markdown, 'Language docs');
  assert.deepEqual((await controls()).map(r => r.expression), ['missing']);
  await h.stop();
});

test('another open file keeps language hover and never reaches the paused adapter', async t => {
  const { h, doc, lookup, controls } = await fixture(t);
  const path = doc.path.replace('main.demo', 'other.demo');
  h.send({ ...doc, path });
  const result = await lookup('alias', { path });
  assert.equal(result.markdown, 'Language docs');
  assert.equal(result.debugContext, undefined);
  assert.deepEqual(await controls(), []);
  await h.stop();
});

test('unsupported adapters use already loaded locals and honor capability changes', async t => {
  const { h, emit, until, lookup, controls } = await fixture(t, { hover: false });
  assert.match((await lookup('alias')).markdown, /owner = Main/);
  assert.equal((await lookup('missing')).markdown, 'Language docs');
  assert.deepEqual(await controls(), []);
  emit('capabilities', { capabilities: { supportsEvaluateForHovers: true } });
  await until('clearHover');
  assert.match((await lookup('alias')).markdown, /owner: string = Main/);
  assert.equal((await controls()).length, 1);
  await h.stop();
});

test('without a provider the path up to the cursor is the expression, never a call or an operator', async t => {
  const { h, controls, lookup } = await fixture(t, {
    name: 'main.txt', text: '😀 世界 hello() x.prop.deep foo->child ...rest (x + 10)',
  });
  const found = {};
  for (const word of ['世界', 'hello', 'prop', 'child', 'rest']) {
    const { markdown, hovers: [{ range }] } = await lookup(word);
    found[markdown.match(/\n(.*): string = Main/)[1]] = [range.start.character, range.end.character];
  }
  assert.deepEqual(found, { 世界: [3, 5], hello: [6, 11], 'x.prop': [14, 20], 'foo->child': [26, 36], rest: [40, 44] });
  assert.equal((await lookup('+')).markdown, '');
  assert.deepEqual((await controls()).map(r => r.expression), Object.keys(found));
  await h.stop();
});

test('without its own answer for hovers a debugger lists the variables along the path', async t => {
  const { h, controls, lookup } = await fixture(t, { name: 'main.txt', text: '  hello() x.prop.deep twin x.none', hover: false, nested: true });
  assert.match((await lookup('hello')).markdown, /hello = world/);
  assert.match((await lookup('deep')).markdown, /x\.prop\.deep = 7/);
  assert.equal((await lookup('twin')).markdown, '');
  assert.equal((await lookup('none')).markdown, '');
  assert.deepEqual(await controls(), []);
  await h.stop();
});

test('a hover has the value itself, whose parts load like those of other values', async t => {
  const long = { variablesReference: 9, indexedVariables: 250, valueLocationReference: 4, result: '\x1b[31mbox\x1b[0m', type: 'Box' };
  const { h, action, until, lookup, context, emit } = await fixture(t, { name: 'main.txt', text: 'box owner', answer: long });
  const { hovers: [{ value, contents }], markdown } = await lookup('box');
  assert.deepEqual(value, { name: 'box', value: long.result, type: 'Box', reference: 9, location: 4 });
  assert.equal(contents[0].value, markdown);
  action('variables', { id: 9, context });
  const { items } = await until('variables', u => u.parent === 9);
  assert.deepEqual(items.map(item => item.name), ['[0..99]', '[100..199]', '[200..249]']);
  // An adapter without an answer for hovers has only what is in the lists.
  emit('capabilities', { capabilities: { supportsEvaluateForHovers: false, supportsANSIStyling: true } });
  await until('clearHover');
  const next = await lookup('owner');
  assert.deepEqual(next.hovers[0].value, { name: 'owner', value: 'Main', reference: 0 });
  await h.stop();
});

test('keyboard hover at end of line and malformed UTF-16 offsets', async t => {
  const { h, lookup, controls } = await fixture(t, { name: 'main.txt', text: 'first\r\n😀 owner' });
  const ask = character => lookup('owner', { position: { line: 1, character } });
  assert.equal((await ask(1)).markdown, '');
  assert.equal((await ask(9)).markdown, '');
  const result = await ask(8);
  assert.match(result.markdown, /owner: string = Main/);
  assert.equal(result.hovers[0].range.start.character, 3);
  assert.deepEqual((await controls()).map(r => r.column), [4]);
  await h.stop();
});

test('cancelled, superseded and edited hovers ignore late replies and cancel the DAP request', async t => {
  const { h, ask, controls, output, doc } = await fixture(t);
  const first = ask('wait');
  await output('Hover pending');
  const second = ask('owner');
  await output('Hover cancelled');
  const replies = [await h.next('lookup'), await h.next('lookup')];
  assert.equal(replies.find(r => r.id === first).markdown, undefined);
  assert.match(replies.find(r => r.id === second).markdown, /owner: string = Main/);
  const requests = await controls();
  assert.equal(requests.find(r => r.command === 'cancel').requestId, requests[0].seq);
  for (const edit of [false, true]) {
    const id = ask('wait');
    await output('Hover pending');
    if (edit) h.send({ ...doc, version: 2, text: 'changed' });
    else h.send({ type: 'cancelLookup', id });
    await output('Hover cancelled');
    assert.equal((await h.next('lookup')).markdown, undefined);
    h.command('threaded.flush');
    await output('Requests flushed');
  }
  await h.stop();
});

test('resume or capability loss cancels adapter work even without DAP cancellation support', async t => {
  const { h, ask, action, emit, output, until, controls } = await fixture(t, { cancel: false });
  for (const resume of [false, true]) {
    ask('wait');
    await output('Hover pending');
    if (resume) action('continue');
    else emit('capabilities', { capabilities: { supportsEvaluateForHovers: false } });
    assert.equal((await h.next('lookup')).debugContext, undefined);
    h.command('threaded.flush');
    await output('Requests flushed');
    if (!resume) {
      emit('capabilities', { capabilities: { supportsEvaluateForHovers: true } });
      await until('clearHover');
    }
  }
  assert.deepEqual((await controls()).map(r => r.command), ['evaluate', 'evaluate']);
  await h.stop();
});

test('disposing a provider cancels its token and restores identifier fallback', async t => {
  const { h, ask, controls, output, lookup } = await fixture(t);
  ask('slow');
  await output('Provider pending');
  h.command('threaded.dropHover');
  await output('Provider cancelled');
  assert.equal((await h.next('lookup')).markdown, undefined);
  assert.match((await lookup('alias')).markdown, /alias: string = Main/);
  assert.deepEqual((await controls()).map(r => r.expression), ['alias']);
  await h.stop();
});

test('adapter text remains in a literal code block and is clipped to a bounded length', async t => {
  const ticks = '```';
  const { h, lookup } = await fixture(t, { value: '\n' + ticks + '\n[link](command:bad)\n' + 'x'.repeat(7000) });
  const { markdown } = await lookup('alias');
  const fence = '````';
  assert.ok(markdown.startsWith(fence + '\nowner'));
  assert.ok(markdown.endsWith('…\n' + fence));
  assert.ok(markdown.length < 4500);
  await h.stop();
});
