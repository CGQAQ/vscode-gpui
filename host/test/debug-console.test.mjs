import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

async function setup(t, options = {}) {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/launch.json'), JSON.stringify({
    configurations: [{ name: 'Console', type: 'threaded', request: 'launch', console: true, ...options }],
  }));
  const h = await launch(t, p, resolve('test/thread-debug'));
  const history = [];
  const action = (action, fields) => h.send({ type: 'debug', action, ...fields });
  const emit = (event, body) => h.send({ type: 'command', id: 'threaded.event', args: [event, body] });
  const until = async (kind, matches = () => true) => {
    for (;;) {
      const { update } = await h.next('debug');
      history.push(update);
      if (update.kind === kind && matches(update)) return update;
    }
  };
  const inspect = async () => { h.command('threaded.inspect'); return (await h.message()).controls; };
  const pause = async (threadId = 0) => {
    emit('stopped', { reason: 'breakpoint', threadId });
    const { context } = await until('stack');
    return (await until('console', u => u.context === context)).context;
  };
  const complete = (context, id, text, offset = text.length) =>
    action('completions', { context, id, text, offset });
  action('start');
  h.result(await h.next('pick'), 0);
  await until('state', u => u.status === 'running');
  const initial = await until('console');
  return { h, action, emit, until, inspect, pause, history, complete, initial };
}

test('console preserves UTF-16 replacement and selection offsets, sort order and frame zero', async t => {
  const { h, complete, inspect, pause, until } = await setup(t, { completions: [
    { label: 'owner', detail: 'worker', type: 'variable', sortText: 'b', start: 3, length: 3 },
    { label: 'ow()', text: 'f(🌕)', selectionStart: 2, selectionLength: 2, sortText: 'a', length: 2 },
    { label: 'overwrite', start: 3, sortText: 'c' }, { label: 'other', start: 3 },
    { label: '🌕.own', length: 999, sortText: 'e' },
    null, { label: 'x', start: 1 }, { label: 'x', start: 7 },
    { label: '🌕', selectionStart: 1 }, { label: 'bad\nline' }, { label: 'x', selectionLength: 1 },
  ] });
  const context = await pause();
  complete(context, 1, '🌕.own', 5);
  const menu = await until('consoleItems');
  assert.deepEqual(menu.items.map(i => i.label), ['🌕.own', 'ow()', 'owner', 'overwrite']);
  const at = label => menu.items.find(item => item.label === label);
  assert.deepEqual(at('ow()'), { label: 'ow()', detail: '', type: 'property', insert: 'f(🌕)',
    start: 5, end: 7, anchor: 2, head: 6 });
  assert.deepEqual(at('owner'), { label: 'owner', detail: 'worker', type: 'variable', insert: 'owner',
    start: 5, end: 8, anchor: 5, head: 5 });
  assert.deepEqual([at('🌕.own'), at('overwrite')].map(i => [i.start, i.end]), [[0, 7], [5, 7]]);
  const [request] = await inspect();
  assert.deepEqual(request, { seq: request.seq, command: 'completions', text: '🌕.own', line: 1, column: 6, frameId: 0 });
  await h.stop();
});

test('new console requests and a frame change cancel outstanding suggestions and ignore late responses', async t => {
  const { h, action, complete, history, inspect, pause, until } = await setup(t, { cancel: true });
  const context = await pause();
  complete(context, 1, 'wait');
  await until('output', u => u.text === 'Completion pending');
  complete(context, 2, 'o');
  assert.equal((await until('consoleItems')).id, 2);
  complete(context, 3, 'wait');
  await until('output', u => u.text === 'Completion pending');
  action('frame', { id: 1, context });
  const frame = await until('stack');
  assert.notEqual(frame.context, context);
  complete(context, 4, 'old');
  action('repl', { expression: 'old', context });
  h.command('threaded.flush');
  await until('output', u => u.text === 'Requests flushed');
  action('repl', { expression: 'owner', context: frame.context });
  await until('output', u => u.text === 'Main');
  const calls = await inspect();
  assert.deepEqual(calls.map(c => c.command), ['completions', 'cancel', 'completions', 'completions', 'cancel', 'evaluate']);
  assert.deepEqual(calls.filter(c => c.command === 'cancel').map(c => c.requestId), [calls[0].seq, calls[3].seq]);
  assert.deepEqual(calls[5], { command: 'evaluate', frameId: 1, context: 'repl', expression: 'owner' });
  assert.deepEqual(history.filter(e => e.kind === 'consoleItems').map(e => e.id), [2]);
  await h.stop();
});

test('running REPL works with no frame, live capabilities and local cancellation without DAP cancel', async t => {
  const { h, action, emit, complete, history, initial, inspect, until } = await setup(t, { console: false });
  assert.equal(initial.triggers, undefined);
  const { context } = initial;
  complete(context, 1, 'ignored');
  action('repl', { expression: 'global', context });
  await until('output', u => u.text === 'global');
  emit('capabilities', { capabilities: { supportsCompletionsRequest: true, completionTriggerCharacters: ['.', ':', null] } });
  assert.deepEqual((await until('console')).triggers, ['.', ':']);
  complete(context, 2, 'wait');
  await until('output', u => u.text === 'Completion pending');
  action('cancelCompletions', { id: 2 });
  h.command('threaded.flush');
  await until('output', u => u.text === 'Requests flushed');
  complete(context, 3, '🌕', 1);
  complete(context, 4, '');
  assert.equal((await until('consoleItems')).id, 4);
  assert.deepEqual(history.filter(e => e.kind === 'consoleItems').map(e => e.id), [4]);
  const calls = await inspect();
  assert.deepEqual(calls.map(c => c.text), ['wait', '']);
  assert.equal(calls[0].frameId, undefined);
  await h.stop();
});

test('multiline input sends the caret line and column but applies offsets to the complete buffer', async t => {
  const { h, complete, initial, inspect, until } = await setup(t, { completions: [
    { label: 'new', start: 4, length: 2 }, { label: 'cross-line', start: 2 },
  ] });
  complete(initial.context, 10, '🌕.\nx1', 5);
  const { items } = await until('consoleItems');
  assert.deepEqual(items.map(item => [item.label, item.start, item.end]), [['new', 6, 8]]);
  const [request] = await inspect();
  assert.equal(request.line, 2);
  assert.equal(request.column, 2);
  await h.stop();
});

test('extensions can reveal, toggle and clear the Debug Console even without an adapter', async t => {
  const h = await launch(t, project(t));
  assert.deepEqual((await h.next('debug')).update, { kind: 'languages', languages: [] });
  for (const [id, kind] of [
    ['workbench.action.debug.selectDebugConsole', 'selectConsole'],
    ['workbench.action.debug.nextConsole', 'nextConsole'],
    ['workbench.action.debug.prevConsole', 'prevConsole'],
    ['repl.action.copyAll', 'copyConsole'],
    ['workbench.debug.action.focusRepl', 'focusConsole'],
    ['workbench.debug.action.toggleRepl', 'toggleConsole'],
    ['workbench.debug.panel.action.clearReplAction', 'clearConsole'],
  ]) {
    h.command(id);
    assert.deepEqual((await h.next('debug')).update, { kind });
  }
  await h.stop();
});
