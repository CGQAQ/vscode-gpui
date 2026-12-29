import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

async function setup(t, options = {}, pair = false) {
  const p = project(t);
  const configurations = ['Front', 'Back'].map(name => ({
    name, request: 'launch', type: 'inline', program: p.path, loadedSources: true, ...options,
  }));
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/launch.json'), JSON.stringify({
    configurations, compounds: [{ name: 'Pair', configurations: ['Front', 'Back'] }],
  }));
  const h = await launch(t, p, resolve('test/inline-debug'));
  const action = (action, fields) => h.send({ type: 'debug', action, ...fields });
  const emit = (command, args) => h.send({ type: 'command', id: 'inline.loaded', args: [command, args] });
  const until = async (kind, matches = () => true) => {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === kind && matches(update)) return update;
    }
  };
  async function pick(label) {
    action('loadedSources');
    const list = await h.next('pick');
    assert.equal(list.title, 'Loaded Sources');
    if (label) {
      const item = list.items.find(item => item.label === label);
      assert.ok(item, JSON.stringify(list.items));
      h.result(list, item.handle);
    }
    return list;
  }
  function tabs(...items) {
    const active = items.length - 1;
    h.send({ type: 'tabs', active,
      tabs: items.map(doc => ({ kind: 'virtual', uri: doc.uri, title: doc.title, id: 'virtual:' + doc.model })),
      groups: [{ id: 1, indices: items.map((_, i) => i), active }],
    });
  }
  async function show(...others) {
    const doc = await h.next('virtualDocument');
    assert.equal(doc.writable, false);
    assert.equal(doc.anchor, undefined);
    tabs(...others, doc);
    h.result(doc);
    return doc;
  }
  action('start', { browses: true });
  h.result(await h.next('pick'), pair ? 2 : 0);
  const status = options.watchFrames ? 'paused' : 'running';
  const { sessions } = await until('sessions', u => u.sessions.every(s => s.status === status));
  if (options.watchFrames) await until('stack');
  return { h, action, emit, pick, until, sessions, path: p.path, show, tabs };
}

test('running adapter lists distinct local and virtual sources, including nested references', async t => {
  const { h, action, pick, show, path, sessions, until } = await setup(t);
  assert.equal(sessions[0].loadedSources, true);
  const list = await pick('runtime.js');
  assert.deepEqual(list.items.map(i => i.label), ['compiled.py', 'missing.js', 'runtime.js', 'slow.js', 'test.js']);
  assert.match(list.items[2].description, /inline.*51/);
  const runtime = await show();
  assert.equal(runtime.title, 'runtime.js');
  assert.equal(runtime.debugSession, sessions[0].id);
  assert.equal(runtime.languageId, 'javascript');
  h.command('inline.inspectSource');
  const source = await h.message();
  assert.equal(source.active, source.expected);
  assert.equal(source.edit, false);
  assert.equal(source.save, false);
  assert.deepEqual(source.requests[0].source.adapterData, { version: 1 });
  await pick('compiled.py');
  const compiled = await show(runtime);
  assert.equal(compiled.languageId, 'python');
  assert.match(compiled.text, /Remote/);
  await pick('test.js');
  const local = await h.next('open');
  assert.equal(local.path, path);
  assert.equal(local.preview, false);
  h.send({ type: 'document', path, version: 1, active: true, text: 'source', languageId: 'javascript' });
  h.result(local);
  action('stop');
  await until('state', u => u.status === 'idle');
  await h.stop();
});

test('paused adapter can open a loaded script from the VS Code command without changing frame', async t => {
  const { h, action, show, until } = await setup(t, { watchFrames: true });
  h.command('workbench.action.debug.showLoadedScripts');
  const list = await h.next('pick');
  h.result(list, list.items.find(item => item.label === 'runtime.js').handle);
  await show();
  action('frame', { id: 1 });
  await until('stack', u => u.selected === 1);
  h.command('inline.listRequests');
  assert.deepEqual(await h.message(), { count: 1 });
  await h.stop();
});

test('loadedSource events work without the optional request, update in place and retire a removed tab', async t => {
  const { h, action, emit, pick, show, until, tabs, sessions } = await setup(t, { loadedSources: false });
  assert.equal(sessions[0].loadedSources, false);
  action('loadedSources');
  assert.match((await h.next('message')).text, /does not report/);
  emit('emitLoaded', { reason: 'new' });
  await until('sessions', u => u.sessions[0].loadedSources);
  const list = await pick('runtime.js');
  assert.equal(list.items.length, 1);
  const first = await show();
  emit('emitLoaded', { reason: 'changed' });
  const updated = await h.next('virtualDocument');
  assert.equal(updated.requestId, undefined);
  assert.equal(updated.model, first.model);
  assert.equal(updated.version, first.version + 1);
  assert.notEqual(updated.text, first.text);
  emit('emitLoaded', { reason: 'removed' });
  const removed = await until('sourceRemoved');
  assert.equal(removed.uri, first.uri);
  assert.equal(removed.session, sessions[0].id);
  tabs();
  h.command('inline.listRequests');
  assert.deepEqual(await h.message(), { count: 0 });
  h.command('inline.inspectSource');
  assert.deepEqual((await h.message()).open, []);
  await h.stop();
});

test('superseded lists and slow sources cannot steal a newer selection', async t => {
  const { h, action, pick, show, until } = await setup(t, { delayList: true });
  action('loadedSources');
  await until('output', u => u.text === 'Waiting for sources');
  await pick('slow.js');
  await until('output', u => u.text === 'Waiting for source');
  await pick('runtime.js');
  const doc = await show();
  assert.equal(doc.title, 'runtime.js');
  assert.doesNotMatch(doc.text, /Stale/);
  await h.stop();
});

test('capability loss, focus changes and stopping cancel old pickers, including late replies', async t => {
  const { h, action, emit, sessions, until, show, pick } = await setup(t, {}, true);
  for (const trigger of ['capability', 'focus', 'stop']) {
    const pending = await pick();
    if (trigger === 'capability') emit('setLoadedCapability', { enabled: false });
    if (trigger === 'focus') action('focus', { id: sessions[1].id });
    if (trigger === 'stop') action('stop');
    assert.equal((await h.next('dismissPick')).requestId, pending.requestId);
    h.result(pending, pending.items.find(i => i.label === 'runtime.js').handle);
    if (trigger === 'capability') {
      await until('sessions', u => !u.sessions[0].loadedSources);
      emit('setLoadedCapability', { enabled: true });
      await until('sessions', u => u.sessions[0].loadedSources);
    }
    if (trigger === 'focus') {
      await until('state', u => u.name === 'Back');
      await pick('runtime.js');
      assert.equal((await show()).debugSession, sessions[1].id);
    }
  }
  await until('sessions', u => u.sessions.length === 1 && u.selected === sessions[0].id);
  await h.stop();
});

for (const [options, message] of [
  [{ emptyList: true }, /No loaded sources/],
  [{ rejectList: true }, /Modules unavailable/],
]) {
  test('empty or failed loadedSources leaves its session running: ' + message, async t => {
    const { h, action } = await setup(t, options);
    action('loadedSources');
    assert.match((await h.next('message')).text, message);
    h.command('inline.sessions');
    assert.equal((await h.message())[0].active, true);
    await h.stop();
  });
}

test('an extension can open a reported reference while running without displaying the picker selection', async t => {
  const { h, pick } = await setup(t);
  const picker = await pick();
  h.result(picker, undefined, false);
  h.command('inline.readSource');
  const source = await h.message();
  assert.equal(source.text, '# Remote\nprint("hello")');
  assert.equal(source.language, 'python');
  assert.equal(source.active, undefined);
  await h.stop();
});

test('unloading a pending stack source prevents a late response from opening it', async t => {
  const { h, action, emit, until, show, pick } = await setup(t, { watchFrames: true, virtualSources: true });
  const first = await h.next('virtualDocument');
  h.result(first);
  action('frame', { id: 3 });
  await until('output', u => u.text === 'Waiting for source');
  emit('emitLoaded', { reason: 'removed', source: { sourceReference: 44 } });
  await until('sourceRemoved');
  await pick('runtime.js');
  assert.equal((await show()).title, 'runtime.js');
  await h.stop();
});

test('a reference-only unload closes its path-qualified tab without retiring unrelated scripts', async t => {
  const { h, pick, show, until, emit, tabs } = await setup(t);
  await pick('runtime.js');
  const runtime = await show();
  await pick('compiled.py');
  const compiled = await show(runtime);
  emit('emitLoaded', { reason: 'removed', source: { sourceReference: 42 } });
  await until('sourceRemoved', u => u.uri === compiled.uri);
  tabs(runtime);
  h.command('inline.inspectSource');
  assert.deepEqual((await h.message()).open, [runtime.uri]);
  await h.stop();
});

test('a running session can bind and reopen a generated source until loadedSource removal', async t => {
  const { h, action, emit, pick, show, tabs, until } = await setup(t);
  await pick('runtime.js');
  const doc = await show();
  const target = { uri: doc.uri, model: doc.model, version: doc.version, sessionId: doc.debugSession, line: 1 };
  action('toggle', target);
  const { generated: [point] } = await until('points', u => u.generated[0]?.verified);
  tabs();
  h.command('inline.inspectSource');
  assert.deepEqual((await h.message()).open, []);
  action('revealGenerated', { id: point.id, sessionId: doc.debugSession });
  const reopened = await h.next('virtualDocument');
  assert.equal(reopened.uri, doc.uri);
  assert.notEqual(reopened.model, doc.model);
  assert.deepEqual(reopened.anchor, { line: 0, character: 0 });
  tabs(reopened);
  h.result(reopened);
  action('toggle', target);
  h.command('inline.generatedPoints');
  const snapshot = await h.message();
  assert.equal(snapshot.points[0].id, point.id);
  assert.equal(snapshot.requests[0].source.sourceReference, 51);
  emit('emitLoaded', { reason: 'removed', source: { sourceReference: 51 } });
  await until('sourceRemoved', u => u.uri === doc.uri);
  h.command('inline.generatedPoints');
  assert.deepEqual((await h.message()).points, []);
  await h.stop();
});
