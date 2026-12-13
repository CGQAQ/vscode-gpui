import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import { launch, project } from './helpers.mjs';

const fixture = 'test/serializer-fixture';
const draft = {
  id: 'old', title: 'Example', viewType: 'test.serialized', owner: 'test.serializer', column: 1, active: false,
};

test('restarts activate onWebviewPanel, preserve opaque JSON and use a fresh two-way panel', async t => {
  const projectDir = project(t);
  const first = await launch(t, projectDir, fixture);
  first.command('test.openSerialized');
  const original = await first.next('panel');
  assert.equal(original.serializer, draft.owner);
  await first.stop();
  const h = await launch(t, projectDir, fixture);
  const state = { $mid: 1, page: 17, label: '東京 😀', nested: ['</script>', false] };
  const saved = { ...draft, id: original.id, title: original.title, state: JSON.stringify(state) };
  h.send({ type: 'restoreWebviews', panels: [saved, saved] });
  assert.deepEqual(await h.message(), { title: original.title, column: 2, active: false, state });
  const panel = await h.next('panel');
  assert.equal(panel.serializer, original.serializer);
  assert.equal(panel.restoredFrom, original.id);
  assert.notEqual(panel.id, original.id);
  assert.equal(panel.enableScripts, true);
  assert.deepEqual(panel.roots, []);
  assert.equal(panel.column, 1);
  assert.equal(panel.background, true);
  assert.deepEqual(await h.next('webviewRestored'), { type: 'webviewRestored', id: panel.id, from: original.id });
  h.send({ type: 'webviewMessage', id: panel.id, message: 'ready' });
  assert.equal(await h.message(), 'ready');
  h.send({ type: 'dispose', id: panel.id });
  await h.stop();
});

test('registration changes affect open panels and restoration waits for a matching owner', async t => {
  const h = await launch(t, project(t), fixture, '../examples/workbench-extension');
  h.command('test.openSerialized');
  const panel = await h.next('panel');
  h.command('test.toggleSerializer');
  assert.equal(await h.message(), false);
  const unsubscribed = await h.next('panel');
  assert.equal(unsubscribed.id, panel.id);
  assert.equal(unsubscribed.serializer, undefined);
  h.send({ type: 'restoreWebviews', panels: [
    { ...draft, id: 'wrong', owner: h.ready.extensions.find(e => e.id !== draft.owner).id.toLowerCase(), state: '"private"' },
    { ...draft, state: 'null' },
  ] });
  h.command('test.toggleSerializer');
  assert.equal(await h.message(), true);
  assert.equal((await h.next('panel')).serializer, draft.owner);
  assert.deepEqual(await h.message(), { title: draft.title, active: false, column: 2, state: null });
  assert.equal((await h.next('panel')).restoredFrom, draft.id);
  await h.stop();
});

test('failed deserialization retracts the provisional tab and explicit disposal retires the snapshot', async t => {
  const h = await launch(t, project(t), fixture);
  h.send({ type: 'restoreWebviews', panels: [{ ...draft, state: '{"fail":true}' }] });
  const panel = await h.next('panel');
  assert.equal((await h.next('dispose')).id, panel.id);
  assert.match((await h.next('error')).text, /Failed test serializer/);
  h.send({ type: 'restoreWebviews', panels: [{ ...draft, id: 'discard', state: '{"cancel":true}' }] });
  assert.equal((await h.next('webviewRestored')).from, 'discard');
  await h.stop(/Error: Failed test serializer/g);
});

test('the page bridge hydrates only the first revision and separates state from extension messages', () => {
  const source = readFileSync(new URL('../../src/webview/bridge.js', import.meta.url), 'utf8');
  const saved = JSON.stringify({ part: 8, text: '😀' });
  const script = source.replace('/*initial-state*/null', JSON.stringify(saved));
  const sent = [];
  const storage = new Map();
  const sessionStorage = {
    setItem: (k, v) => storage.set(k, v), removeItem: k => storage.delete(k), getItem: k => storage.get(k) ?? null,
  };
  const base = 'vscode-resource://local/.gpui-webview/';
  const load = rev => {
    const window = {
      ipc: { postMessage: m => sent.push(m) }, addEventListener() {}, postMessage() {}, location: { href: base + rev },
    };
    window.top = window;
    runInNewContext(script, { window, sessionStorage });
    return window.acquireVsCodeApi();
  };
  const first = load(1);
  assert.equal(JSON.stringify(first.getState()), saved);
  assert.equal(first.setState(null), null);
  assert.equal(sent.shift(), 'state:' + base + '1\nnull');
  const second = load(2);
  assert.equal(second.getState(), null);
  second.setState(undefined);
  assert.equal(sent.shift(), 'state:' + base + '2\n');
  const third = load(3);
  assert.equal(third.getState(), undefined);
  third.postMessage({ state: 'normal message' });
  assert.deepEqual(JSON.parse(sent.shift()), { url: base + '3', message: { state: 'normal message' }, buffers: [] });
  // A late callback from the old document keeps its original address.
  second.postMessage('late');
  assert.deepEqual(JSON.parse(sent.shift()), { url: base + '2', message: 'late', buffers: [] });
});
