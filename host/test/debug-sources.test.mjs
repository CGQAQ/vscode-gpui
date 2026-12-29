import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

async function fixture(t, compound = false, options = {}) {
  const p = project(t);
  const configurations = ['Front', 'Back'].map(name => ({
    name, type: 'inline', request: 'launch', program: p.path, watchFrames: true, virtualSources: true, ...options,
  }));
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/launch.json'), JSON.stringify({
    configurations, compounds: [{ name: 'Pair', configurations: ['Front', 'Back'] }],
  }));
  const h = await launch(t, p, resolve('test/inline-debug'));
  const action = (action, args) => h.send({ type: 'debug', action, ...args });
  const frame = id => action('frame', { id });
  async function until(kind, matches = () => true) {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === kind && matches(update)) return update;
    }
  }
  function tabs(...docs) {
    const active = docs.length - 1;
    h.send({ type: 'tabs', active,
      tabs: docs.map(doc => ({ kind: 'virtual', uri: doc.uri, title: doc.title, id: 'virtual:' + doc.model })),
      groups: [{ id: 1, indices: docs.map((_, i) => i), active }],
    });
  }
  async function show(...others) {
    const doc = await h.next('virtualDocument');
    assert.equal(doc.writable, false);
    assert.equal(doc.preview, false);
    const { uri, version, model, anchor, activePosition } = doc;
    assert.deepEqual(anchor, activePosition);
    tabs(...others, doc);
    h.send({ type: 'virtualSelection', uri, version, model, anchor, activePosition });
    h.result(doc);
    return doc;
  }
  async function inspect() {
    h.command('inline.inspectSource');
    return h.message();
  }
  action('start', { browses: true });
  h.result(await h.next('pick'), compound ? 2 : 0);
  const points = async (...args) => {
    h.send({ type: 'command', id: 'inline.generatedPoints', args });
    return h.message();
  };
  const emit = (command, args) => h.send({ type: 'command', id: 'inline.loaded', args: [command, args] });
  return { h, action, frame, until, show, tabs, inspect, points, emit, path: p.path };
}

test('source reference overrides disk paths, preserves adapter data, MIME and read-only editor identity', async t => {
  const { h, action, frame, until, show, tabs, inspect, path } = await fixture(t);
  const first = await until('stack');
  const [generated, remote, , , local] = first.frames;
  assert.equal(remote.path, undefined);
  assert.equal(remote.sourceName, 'generated.py');
  assert.equal(local.path, path);
  assert.equal(local.uri, undefined);
  const a = await show();
  assert.equal(a.debugContext, first.context);
  assert.equal(a.uri, generated.uri);
  assert.equal(a.title, 'Generated');
  assert.equal(a.languageId, 'javascript');
  assert.deepEqual(a.anchor, { line: 1, character: 6 });
  const before = await inspect();
  assert.equal(before.active, a.uri);
  assert.equal(before.active, before.expected);
  assert.equal(before.text, a.text);
  assert.equal(before.language, 'javascript');
  assert.equal(before.save, false);
  assert.equal(before.edit, false);
  assert.deepEqual(before.requests, [{ sourceReference: 41,
    source: { name: 'Generated', sourceReference: 41, adapterData: { revision: 7 } } }]);
  frame(1);
  const b = await show(a);
  assert.equal(b.uri, remote.uri);
  assert.notEqual(b.uri, a.uri);
  assert.equal(b.languageId, 'python');
  assert.deepEqual(b.anchor, { line: 1, character: 1 });
  const after = await inspect();
  assert.equal(after.active, after.expected);
  assert.equal(after.requests.at(-1).source.path, path);
  assert.equal(after.text, '# Remote\nprint("hello")');
  frame(0);
  const updated = await show(b);
  assert.equal(updated.model, a.model);
  assert.equal(updated.version, a.version + 1);
  assert.match(updated.text, /answer = 3/);
  frame(4);
  await until('stack', u => u.selected === 4);
  assert.equal((await inspect()).requests.length, 3);
  action('stop');
  await until('state', u => u.status === 'idle');
  tabs();
  assert.deepEqual((await inspect()).open, []);
  await h.stop();
});

test('slow and rejected sources do not replace another frame, block scopes or end debugging', async t => {
  const { h, action, frame, until, show, inspect } = await fixture(t);
  const original = await show();
  frame(3);
  await until('stack', u => u.selected === 3);
  await until('variables', u => u.parent === 1);
  frame(1);
  const remote = await show(original);
  assert.equal(remote.title, 'generated.py');
  for (const [id, error] of [[2, /missing.ts.*Generated module unloaded/], [5, /Source 45.*text document/]]) {
    frame(id);
    const failure = await h.next('message');
    assert.equal(failure.level, 'warn');
    assert.match(failure.text, error);
    await until('output', u => u.text === failure.text);
  }
  frame(0);
  const valid = await show(remote);
  assert.equal(valid.uri, original.uri);
  assert.equal((await inspect()).open.length, 2);
  action('stop');
  await until('state', u => u.status === 'idle');
  await h.stop();
});

test('only a focused session requests sources and peers can safely reuse the same reference', async t => {
  const { h, action, until, show, tabs, inspect } = await fixture(t, true);
  const { sessions: [front, back] } = await until('sessions', u => u.sessions.every(s => s.status === 'paused'));
  const a = await show();
  assert.equal(a.debugSession, front.id);
  action('focus', { id: back.id });
  const b = await show(a);
  assert.equal(b.debugSession, back.id);
  assert.notEqual(a.uri, b.uri);
  assert.match(a.text, /Front/);
  assert.match(b.text, /Back/);
  assert.equal((await inspect()).requests.length, 1);
  action('stop');
  await until('sessions', u => u.sessions.length === 1 && u.selected === front.id);
  tabs(a);
  const again = await show();
  assert.equal(again.uri, a.uri);
  assert.equal(again.model, a.model);
  assert.deepEqual((await inspect()).open, [a.uri]);
  action('stop');
  await until('state', u => u.status === 'idle');
  tabs();
  await h.stop();
});

test('an extension can open another stack source by session URI without stealing focus', async t => {
  const { h, action, until, show, tabs, inspect } = await fixture(t);
  const stack = await until('stack');
  const original = await show();
  h.command('inline.readSource');
  const other = await h.message();
  assert.equal(other.uri, stack.frames[1].uri);
  assert.equal(other.text, '# Remote\nprint("hello")');
  assert.equal(other.language, 'python');
  assert.equal(other.active, original.uri);
  action('stop');
  await until('state', u => u.status === 'idle');
  tabs();
  assert.deepEqual((await inspect()).open, []);
  await h.stop();
});

const target = (doc, line = 1) => ({ uri: doc.uri, model: doc.model, version: doc.version,
  sessionId: doc.debugSession, line });

test('generated breakpoints preserve Source metadata, resolve moved lines, and disappear with their session', async t => {
  const { h, action, until, show, points, emit } = await fixture(t, false, { moveGenerated: 2 });
  const doc = await show();
  action('toggle', target(doc));
  const state = await until('points', u => u.generated[0]?.verified);
  const [bp] = state.generated;
  assert.equal(state.points.length, 0);
  assert.equal(bp.line, 2);
  assert.equal(bp.requested, 1);
  const snapshot = await points();
  assert.deepEqual(snapshot.requests, [{
    source: { name: 'Generated', sourceReference: 41, adapterData: { revision: 7 } }, lines: [1], breakpoints: [{ line: 1 }],
    sourceModified: false,
  }]);
  assert.equal(snapshot.points[0].raw.line, 2);
  assert.equal(snapshot.points[0].uri, doc.uri);
  assert.equal(snapshot.points[0].line, 0);
  emit('resolvedSource', { line: 1 });
  await until('points', u => u.generated[0]?.line === 1 && u.generated[0]?.verified);
  action('edit', { ...target(doc, 2), expectedId: bp.id, field: 'condition', value: 'stale' });
  assert.equal((await points()).requests.length, 1);
  action('stop');
  await until('state', u => u.status === 'idle');
  assert.deepEqual((await points()).points, []);
  assert.deepEqual((await points('add', doc.uri)).points, []);
  await h.stop();
});

test('editing generated points never aliases disk or sends stale model identity and ignores stale DAP replies', async t => {
  const { h, action, frame, until, show, points, path } = await fixture(t, false,
    { exceptionCaps: { supportsConditionalBreakpoints: true, supportsLogPoints: true } });
  const a = await show();
  frame(1);
  const doc = await show(a);
  for (const stale of [{ model: doc.model + 1 }, { version: doc.version + 1 }, { sessionId: 'other' }, { path }]) {
    action('toggle', { ...target(doc), ...stale });
  }
  const edit = value => action('edit', { ...target(doc), field: 'condition', value });
  edit('delay');
  await until('output', u => u.text === 'Binding generated source');
  edit('new');
  await until('points', u => u.generated[0]?.verified && u.generated[0]?.condition === 'new');
  action('sync', { points: [{ path, line: 1, enabled: true }] });
  const current = await until('points', u => u.points[0]?.verified);
  assert.equal(current.generated[0].verified, true);
  const { requests, points: [bp] } = await points();
  assert.equal(requests.length, 2);
  assert.deepEqual(requests[1], {
    source: { name: 'generated.py', path, sourceReference: 42 }, lines: [1], breakpoints: [{ line: 1, condition: 'new' }],
    sourceModified: false,
  });
  assert.equal(bp.condition, 'new');
  edit('reject');
  const failed = await until('points', u => u.generated[0]?.verified === false);
  assert.match(failed.generated[0].message, /Generated instructions unavailable/);
  action('removeGenerated', { id: bp.id, sessionId: doc.debugSession });
  await until('points', u => !u.generated.length);
  assert.deepEqual((await points()).requests.at(-1).breakpoints, []);
  await h.stop();
});

test('extension breakpoints bind only to the owning session and unload invalidates the original URI', async t => {
  const { h, action, until, show, points, emit } = await fixture(t, true);
  const { sessions: [, back] } = await until('sessions', u => u.sessions.every(s => s.status === 'paused'));
  const a = await show();
  const added = await points('add');
  assert.deepEqual(added.requests[0].breakpoints, [{ line: 1, column: 4 }]);
  action('focus', { id: back.id });
  const b = await show(a);
  assert.deepEqual((await points()).requests, []);
  action('toggle', target(b));
  await until('points', u => u.generated[0]?.uri === b.uri && u.generated[0]?.verified);
  emit('emitLoaded', { reason: 'removed', source: { sourceReference: 41 } });
  await until('sourceRemoved', u => u.uri === b.uri);
  assert.deepEqual((await points()).points.map(p => p.uri), [a.uri]);
  action('focus', { id: a.debugSession });
  await show();
  assert.deepEqual((await points('remove')).requests.at(-1).breakpoints, []);
  await h.stop();
});

test('Run to Cursor preserves generated breakpoints through a real stopped event and refreshes changed adapterData', async t => {
  const { h, action, until, show, points, emit } = await fixture(t, false, { generatedStop: true });
  const doc = await show();
  action('toggle', target(doc));
  await until('points', u => u.generated[0]?.verified);
  action('runToCursor', { uri: doc.uri, sessionId: doc.debugSession, line: 2, column: 1, context: doc.debugContext });
  await until('state', u => u.reason === 'breakpoint');
  const stop = await until('stack', u => u.context !== doc.debugContext);
  assert.equal(stop.frames[0].line, 1);
  const refreshed = await show();
  const { requests } = await points();
  assert.deepEqual(requests.map(r => r.breakpoints), [
    [{ line: 1 }], [{ line: 1 }, { line: 2, column: 1 }], [{ line: 1 }],
  ]);
  emit('emitLoaded', { reason: 'changed', source: { name: 'Generated', sourceReference: 41, adapterData: { revision: 55 } } });
  await until('points', u => u.generated[0]?.verified && u.generated[0]?.uri === refreshed.uri);
  assert.deepEqual((await points()).requests.at(-1).source.adapterData, { revision: 55 });
  await h.stop();
});
