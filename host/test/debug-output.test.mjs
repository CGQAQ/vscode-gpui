import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

async function setup(t, options = {}) {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/launch.json'), JSON.stringify({
    configurations: [{ name: 'Output', type: 'threaded', request: 'launch', console: true, ...options }],
  }));
  const h = await launch(t, p, resolve('test/thread-debug'));
  const action = (action, fields) => h.send({ type: 'debug', action, ...fields });
  const emit = (event, body) => h.send({ type: 'command', id: 'threaded.event', args: [event, body] });
  const until = async (kind, matches = () => true) => {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === kind && matches(update)) return update;
    }
  };
  const line = async () => {
    const { kind, session, console, ...line } = await until('output');
    assert.equal(session, console);
    return line;
  };
  action('start');
  h.result(await h.next('pick'), 0);
  await until('state', u => u.status === 'running');
  return { ...p, h, action, emit, until, line, initial: await until('console') };
}

const plain = { stream: 'stdout', styled: true };
const row = (name, value, variablesReference = 0, more) => ({ name, value, variablesReference, ...more });

test('output says which line of the program wrote it, and groups can have a place too', async t => {
  const { h, root, action, emit, until, line } = await setup(t);
  const path = join(root, 'demo.js');
  const source = { name: 'demo.js', path };
  emit('output', { output: 'here\n', source, line: 3 });
  assert.deepEqual(await line(), { text: 'here\n', ...plain, source: { name: 'demo.js', path, line: 3, column: 1 } });
  emit('output', { output: 'Group', group: 'startCollapsed', source: { path }, line: 4, column: 7 });
  assert.deepEqual(await line(), { text: 'Group', group: 'startCollapsed', ...plain,
    source: { name: 'demo.js', path, line: 4, column: 7 } });
  emit('output', { output: '', group: 'end' });
  assert.deepEqual(await line(), { text: '', group: 'end', ...plain });
  emit('output', { output: 'no line\n', source });
  emit('output', { output: 'hidden', category: 'telemetry' });
  emit('output', { output: 'bad\n', category: 'stderr' });
  assert.deepEqual(await line(), { text: 'no line\n', ...plain });
  assert.deepEqual(await line(), { text: 'bad\n', stream: 'stderr', styled: true });
  emit('output', { output: 'made\n', source: { name: 'made.js', path: 'made.js', sourceReference: 5 }, line: 1, column: 2 });
  const made = (await line()).source;
  assert.equal(made.name, 'made.js');
  assert.equal(made.path, undefined);
  action('openSource', made);
  const doc = await h.next('virtualDocument');
  assert.deepEqual([doc.uri, doc.text, doc.activePosition], [made.uri, 'demo', { line: 0, character: 1 }]);
  h.result(doc);
  await h.stop();
});

test('output with values keeps its place among other output', async t => {
  const { h, emit, line } = await setup(t, { values: {
    51: [row('0', '{…}', 60, { type: 'object' })], 52: [row('0', '1', 0, { type: 'number' }), row('1', '[2]', 61)],
    60: [row('id', "'a'", 0, { evaluateName: 'cat.id' }), row('later', '…', 62, { presentationHint: { lazy: true } })],
    62: [row('', '7')],
  } });
  emit('output', { output: 'cat\n', variablesReference: 51 });
  emit('output', { output: 'two\n', variablesReference: 52, category: 'console' });
  emit('output', { output: 'lost\n', variablesReference: 99 });
  emit('output', { output: 'last\n' });
  assert.deepEqual(await line(), { text: 'cat\n', reference: 60, ...plain });
  assert.deepEqual(await line(), { text: '1', value: true, type: 'number', reference: 0, stream: 'console' });
  assert.deepEqual(await line(), { text: '[2]', value: true, reference: 61, stream: 'console' });
  assert.deepEqual(await line(), { text: 'lost\n', reference: 0, ...plain });
  assert.deepEqual(await line(), { text: 'last\n', ...plain });
  await h.stop();
});

test('answers have a type, values and styles only if the debugger says so', async t => {
  const { h, emit, action, until, line, initial } = await setup(t, { styling: true, answers: {
    cat: { result: '{…}', type: 'Cat', variablesReference: 60 }, wrong: null,
  }, values: { 31: [], 60: [row('id', '7', 0, { type: 'number' })] } });
  const { context } = initial;
  action('repl', { expression: 'cat', context });
  assert.deepEqual(await line(), { text: 'cat', input: true });
  assert.deepEqual(await line(), { text: '{…}', value: true, type: 'Cat', reference: 60, expression: 'cat', styled: true });
  action('repl', { expression: 'wrong', context });
  assert.deepEqual(await line(), { text: 'wrong', input: true });
  assert.deepEqual(await line(), { text: 'Unknown symbol', value: true, failed: true, expression: 'wrong' });
  const owner = context.slice(0, context.lastIndexOf(':'));
  const open = id => action('consoleValues', { session: owner, console: owner, line: 4, id });
  open(60);
  assert.deepEqual(await until('consoleValues'), { kind: 'consoleValues', console: owner, line: 4, parent: 60,
    items: [{ name: 'id', value: '7', reference: 0, type: 'number' }] });
  open(99);
  assert.deepEqual((await until('consoleValues')).items, [{ name: '', value: 'No such values', reference: 0, failed: true }]);
  // An answer can have changed the program, so the values of the frame come again.
  emit('stopped', { reason: 'breakpoint', threadId: 0 });
  const stop = await until('stack');
  const before = (await until('console', u => u.context === stop.context)).context;
  action('repl', { expression: 'cat', context: before });
  const { quiet } = await until('stack', u => u.context !== stop.context);
  assert.equal(quiet, true);
  // The console stays at the same place.
  action('repl', { expression: 'cat', context: before });
  assert.equal((await line()).input, true);
  await h.stop();
});
