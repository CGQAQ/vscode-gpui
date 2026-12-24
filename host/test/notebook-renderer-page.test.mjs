// Exercise the exact webview bootstrap with an in-memory message bridge,
// including failures and teardown that are difficult to observe after WKWebView closes.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

const script = readFileSync('../src/workbench/notebook/renderer.js', 'utf8');
const bootstrap = new Function('acquireVsCodeApi', 'document', 'addEventListener', 'ResizeObserver', script);
function page(scripts) {
  let state;
  const listeners = {};
  const element = { events: [] };
  const sent = [];
  const deliver = data => listeners.message({ data });
  const { promise, resolve } = Promise.withResolvers();
  bootstrap(() => ({
    getState: () => state,
    setState: value => { state = value; },
    postMessage(data) {
      sent.push(data);
      if (data.op === 'failed') resolve();
      if (data.op !== 'load') return;
      const src = 'data:text/javascript,' + encodeURIComponent(scripts[data.renderer].source);
      queueMicrotask(() => deliver({ op: 'module', renderer: data.renderer, src }));
    },
  }), { getElementById: () => element }, (name, fn) => { listeners[name] = fn; }, class {
    observe() { resolve(); }
    disconnect() { element.events.push('disconnect'); }
  });
  const modules = Object.entries(scripts).map(([id, { parent, messaging }]) => ({ id, parent, messaging, dependencies: [] }));
  deliver({ op: 'render', renderer: 'base', output: 'abc', data: '', modules, preloads: [] });
  return { element, sent, deliver, listeners, finished: promise, close: () => listeners.pagehide() };
}

test('renderer page caches APIs, scopes state and listeners, and aborts and disposes once', { timeout: 3000 }, async () => {
  const p = page({
    base: { messaging: true, source: `export function activate(context) {
      let root;
      context.setState('original');
      return {
        renderOutputItem(item, element, signal) {
          root = element;
          signal.addEventListener('abort', () => root.events.push('abort'));
          context.onDidReceiveMessage(msg => root.events.push('base ' + msg));
          element.events.push(context.getState());
          this.decorate(element);
        },
        disposeOutputItem(id) { root.events.push('base disposed ' + id); },
      };
    }` },
    child: { parent: 'base', messaging: true, source: `export async function activate(context) {
      let root;
      const parent = await context.getRenderer('base');
      const [a, b] = await Promise.all([context.getRenderer('helper'), context.getRenderer('helper')]);
      if (a !== b || await context.getRenderer('missing')) throw new Error('Bad lookup');
      context.setState(a.label);
      parent.decorate = element => {
        root = element;
        context.onDidReceiveMessage(msg => root.events.push('child ' + msg));
        root.events.push(context.getState());
      };
      return { disposeOutputItem(id) { root.events.push('child disposed ' + id); } };
    }` },
    broken: { parent: 'child', source: 'export function activate() { throw new Error("optional extension"); }' },
    helper: { source: 'export function activate() { return { label: "decorated" }; }' },
  });
  await p.finished;
  assert.equal(p.sent.filter(e => e.op === 'load' && e.renderer === 'helper').length, 1);
  assert.match(p.sent.find(e => e.op === 'warning').reason, /optional extension/);
  p.deliver({ op: 'message', renderer: 'child', message: 'one' });
  p.deliver({ op: 'message', renderer: 'base', message: 'two' });
  p.deliver({ op: 'dispose' });
  p.close();
  p.deliver({ op: 'message', renderer: 'child', message: 'late' });
  assert.deepEqual(p.element.events, ['original', 'decorated', 'child one', 'base two',
    'abort', 'disconnect', 'base disposed abc', 'child disposed abc']);
});

test('getRenderer cycles fail the output without hanging the page', { timeout: 3000 }, async () => {
  const p = page({
    base: { source: 'export function activate(context) { return context.getRenderer("helper"); }' },
    helper: { source: 'export function activate(context) { return context.getRenderer("base"); }' },
  });
  await p.finished;
  assert.match(p.sent.at(-1).reason, /Cyclic getRenderer/);
});

test('a page gives away the keys that leave it, but only unused ones', { timeout: 3000 }, async () => {
  const p = page({ base: { source: 'export function activate() { return { renderOutputItem() {} }; }' } });
  await p.finished;
  const mac = /^Mac/.test(navigator.platform);
  const press = (key, held = {}, defaultPrevented = false) => {
    let taken = false;
    p.sent.length = 0;
    p.listeners.keydown({ key, shiftKey: false, ctrlKey: false, metaKey: false, altKey: false, defaultPrevented,
      preventDefault() { taken = true; }, ...held });
    assert.equal(taken, p.sent.length === 1);
    return p.sent[0]?.to;
  };
  const move = { ctrlKey: true, metaKey: mac };
  assert.equal(press('Escape'), 'list');
  assert.equal(press('Escape', {}, true), undefined);
  assert.equal(press('ArrowDown', move), 'next');
  assert.equal(press('ArrowUp', { ...move, shiftKey: !mac }), 'text');
  for (const key of ['ArrowDown', 'ArrowUp', 'a', 'Tab']) assert.equal(press(key), undefined);
  assert.equal(press('ArrowDown', { ...move, altKey: true }), undefined);
});

test('all of a page is selected with the other outputs until a click in it', { timeout: 3000 }, async t => {
  const p = page({ base: { source: 'export function activate() { return { renderOutputItem() {} }; }' } });
  await p.finished;
  const done = [];
  globalThis.getSelection = () => ({
    selectAllChildren: node => done.push(node === p.element && 'all'), removeAllRanges: () => done.push('none'),
  });
  t.after(() => { delete globalThis.getSelection; });
  const copies = isTrusted => {
    let taken = false;
    p.listeners.copy({ isTrusted, preventDefault() { taken = true; } });
    return taken;
  };
  p.sent.length = 0;
  const mac = /^Mac/.test(navigator.platform);
  p.listeners.keydown({ key: 'a', ctrlKey: !mac, metaKey: mac, preventDefault() {} });
  p.deliver({ op: 'select', all: false });
  p.listeners.pointerdown();
  assert.deepEqual([done, copies(true)], [[], false]);
  p.deliver({ op: 'select', all: true });
  assert.deepEqual([copies(true), copies(false)], [true, false]);
  p.deliver({ op: 'select', all: false });
  assert.deepEqual([done, copies(true)], [['all', 'none'], false]);
  p.deliver({ op: 'select', all: true });
  p.listeners.pointerdown();
  // The click has another selection already.
  p.deliver({ op: 'select', all: false });
  assert.deepEqual(done, ['all', 'none', 'all']);
  assert.deepEqual(p.sent.map(({ op }) => op), ['selectAll', 'copyAll', 'selectOther']);
});
