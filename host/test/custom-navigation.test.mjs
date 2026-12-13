import assert from 'node:assert/strict';
import { cpSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const fixture = resolve('test/custom-navigation-fixture');
const pos = (line, character) => ({ line, character });
const initial = [pos(0, 2), pos(0, 2)];
const alpha = [pos(0, 2), pos(0, 7)];
const beta = [pos(2, 2), pos(2, 9)];
const reverse = [beta[1], beta[0]];

async function setup(t) {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const run = (name, ...args) => h.send({ type: 'command', id: 'test.navigation.' + name, args });
  const inspect = () => { run('inspect'); return h.message(); };
  async function hold(action) {
    run('hold', action);
    assert.equal(await h.message(), 'armed');
  }
  async function open(name = 'test.navdoc', pending = false) {
    const path = join(p.root, name);
    const doc = { type: 'document', path, version: 7, text: '# Alpha\r\nfirst\r\n# Beta 😀\r\nsecond\r\n',
      languageId: 'plaintext', active: true, dirty: true };
    writeFileSync(path, 'older contents');
    h.send(doc);
    h.send({ type: 'openEditor', path, auto: true });
    const first = await h.next('panel');
    const { id } = first;
    assert.equal(first.custom.path, path);
    assert.equal(first.custom.binary, false);
    assert.ok(first.html.includes('open:0'));
    h.send({ type: 'panelFocus', id });
    h.send({ type: 'blur' });
    const nav = (op, args) => h.send({ type: 'customNavigation', id, op, version: doc.version, ...args });
    const update = async selection => {
      assert.deepEqual(await h.next('customNavigation'), {
        type: 'customNavigation', id, version: doc.version, enabled: true, ...(selection && { selection }),
      });
    };
    const marker = async value => {
      const panel = await h.next('panel');
      assert.equal(panel.id, id);
      assert.ok(panel.html.includes(value), panel.html);
    };
    if (!pending) await update(initial);
    return { id, doc, path, nav, marker, update };
  }
  return { h, open, run, inspect, hold };
}

test('navigation resolves after the text panel and its symbols use the live model while the text editor is blurred', async t => {
  const { h, open, inspect } = await setup(t);
  const { id, doc, path } = await open();
  assert.deepEqual(await inspect(), [['resolve', path, true, doc.version]]);
  const symbols = async (session, panel, version = doc.version) => {
    h.send({ type: 'documentSymbols', id: panel, session, path, version });
    const reply = await h.next('documentSymbols');
    assert.equal(reply.session, session);
    assert.equal(reply.id, panel);
    return reply.items;
  };
  assert.deepEqual(await symbols(1, id), [
    { name: 'Alpha', kind: 2, detail: 'Heading', start: alpha[0], end: alpha[1], body: [{ line: 0, character: 0 }, { line: 1, character: 5 }] },
    { name: 'Beta 😀', kind: 2, detail: 'Heading', start: beta[0], end: beta[1], body: [{ line: 2, character: 0 }, { line: 3, character: 6 }] },
  ]);
  assert.deepEqual(await symbols(2, 'unknown'), []);
  assert.deepEqual(await symbols(3, id, 6), []);
  assert.deepEqual(await symbols(4, undefined), []);
  await h.stop();
});

test('symbol preview preserves focus and Escape restores the original opaque view state once', async t => {
  const { h, open, inspect } = await setup(t);
  const { nav, path, marker } = await open();
  nav('capture', { state: 0 });
  await marker('capture:0');
  nav('reveal', { range: beta, preserveFocus: true });
  await marker('preview:2');
  assert.ok(!h.pendingTypes().includes('customNavigation'));
  nav('restore', { state: 0 });
  await marker('restore:0');
  nav('restore', { state: 0 });
  assert.deepEqual(await inspect(), [
    ['resolve', path, true, 7], ['capture', path, 0],
    ['preview', path, true, [2, 2], [2, 9], true, false, null],
    ['restore', path, true, 0],
  ]);
  await h.stop();
});

test('committed reveals carry directional selections and retire captured previews', async t => {
  const { h, open, inspect, run } = await setup(t);
  const { nav, path, marker, update } = await open();
  nav('capture', { state: 11 });
  await marker('capture:0');
  nav('reveal', { range: beta, selection: reverse, preserveFocus: false });
  await marker('commit:2');
  await update(reverse);
  nav('restore', { state: 11 });
  assert.deepEqual((await inspect()).slice(1), [
    ['capture', path, 0], ['commit', path, true, [2, 2], [2, 9], false, true, [[2, 9], [2, 2]]],
  ]);
  run('select', path, null);
  await update(undefined);
  run('select', path, [0, 2, 0, 4], [0, 2, 0, 7]);
  await update(alpha);
  run('select', path, [2, 2, 2, 8]); // Mid-surrogate in the heading.
  await update(undefined);
  await h.stop();
});

test('restore waits for a pending capture and explicitly released captures cannot be replayed', async t => {
  const { h, open, hold, run, inspect } = await setup(t);
  const { nav, marker } = await open();
  await hold('capture');
  nav('capture', { state: 1 });
  assert.equal(await h.message(), 'waiting');
  await marker('capture:0');
  nav('reveal', { range: beta, preserveFocus: true });
  await marker('preview:2');
  nav('restore', { state: 1 });
  run('resume');
  await marker('restore:0');
  nav('capture', { state: 2 });
  await marker('capture:0');
  nav('release', { state: 2 });
  nav('restore', { state: 2 });
  assert.deepEqual((await inspect()).map(e => e[0]), ['resolve', 'capture', 'preview', 'restore', 'capture']);
  await h.stop();
});

test('invalid coordinates, stale versions and foreign panel state handles never reach a controller', async t => {
  const { h, open, inspect } = await setup(t);
  const a = await open();
  a.nav('capture', { state: 3 });
  await a.marker('capture:0');
  const b = await open('other.navdoc');
  b.nav('restore', { state: 3 });
  b.nav('capture', { state: -1 });
  b.nav('reveal', { version: 6, range: beta });
  b.nav('reveal', { range: reverse });
  b.nav('reveal', { range: [pos(null, 2), alpha[1]] });
  b.nav('reveal', { range: [pos(2, 8), beta[1]] });
  b.nav('reveal', { range: [alpha[0], pos(10, 0)] });
  b.nav('reveal', { range: beta, selection: [pos(0, 100), alpha[1]] });
  b.nav('reveal', { range: beta, preserveFocus: true });
  await b.marker('preview:2');
  h.send({ type: 'panelFocus', id: a.id });
  a.nav('restore', { state: 3 });
  await a.marker('restore:0');
  assert.deepEqual((await inspect()).map(([action, path]) => [action, path]), [
    ['resolve', a.path], ['capture', a.path], ['resolve', b.path], ['preview', b.path], ['restore', a.path],
  ]);
  await h.stop();
});

test('superseding a reveal and cancelling a restore reach the controller cancellation tokens', async t => {
  const { h, open, hold, inspect } = await setup(t);
  const { nav, marker } = await open();
  nav('capture', { state: 1 });
  await marker('capture:0');
  await hold('reveal');
  nav('reveal', { range: alpha, preserveFocus: true });
  assert.equal(await h.message(), 'waiting');
  nav('reveal', { range: beta, preserveFocus: true });
  assert.equal(await h.message(), 'cancelled');
  await marker('preview:2');
  await hold('restore');
  nav('restore', { state: 1 });
  assert.equal(await h.message(), 'waiting');
  nav('cancel');
  assert.equal(await h.message(), 'cancelled');
  nav('restore', { state: 1 });
  assert.deepEqual((await inspect()).map(e => e[0]), ['resolve', 'capture', 'preview', 'preview', 'restore']);
  assert.ok(!h.pendingTypes().includes('panel'));
  await h.stop();
});

test('unregistering disposes controllers and disables navigation without closing their panels', async t => {
  const { h, open, inspect, run } = await setup(t);
  const { id, nav, path } = await open();
  run('unregister');
  assert.deepEqual(await h.next('customNavigation'), { type: 'customNavigation', id, enabled: false });
  nav('reveal', { range: beta });
  h.send({ type: 'dispose', id });
  assert.deepEqual(await inspect(), [['resolve', path, true, 7], ['dispose', path]]);
  assert.ok(!h.pendingTypes().includes('dispose'));
  await h.stop();
});

test('model changes cancel navigation and invalidate old selections and captured state', async t => {
  const { h, open, hold, inspect } = await setup(t);
  const { id, nav, marker, update, doc } = await open();
  nav('capture', { state: 6 });
  await marker('capture:0');
  await hold('reveal');
  nav('reveal', { range: beta, preserveFocus: true });
  assert.equal(await h.message(), 'waiting');
  h.send(Object.assign(doc, { active: false, text: '# Alpha\nnew body', version: 8 }));
  assert.equal(await h.message(), 'cancelled');
  await update(undefined);
  nav('restore', { state: 6 });
  nav('reveal', { range: alpha, version: 7 });
  nav('reveal', { range: alpha, selection: alpha });
  await marker('commit:0');
  await update(alpha);
  h.send({ type: 'close', path: doc.path });
  assert.deepEqual(await h.next('customNavigation'), { type: 'customNavigation', id, enabled: false });
  assert.deepEqual((await inspect()).map(e => e[0]), ['resolve', 'capture', 'preview', 'commit', 'dispose']);
  await h.stop();
});

test('closing during navigation resolution cancels it and disposes a late controller', async t => {
  const { h, open, inspect, hold } = await setup(t);
  await inspect(); // Activate the fixture before the panel opens.
  await hold('resolve');
  const { id, path } = await open('late.navdoc', true);
  assert.equal(await h.message(), 'waiting');
  h.send({ type: 'dispose', id });
  assert.equal(await h.message(), 'cancelled');
  assert.deepEqual(await inspect(), [['resolve', path, true, 7], ['dispose', path]]);
  assert.ok(!h.pendingTypes().includes('customNavigation'));
  await h.stop();
});

test('registering a navigation controller requires the proposed API', async t => {
  const p = project(t);
  const root = join(p.dir, 'denied');
  cpSync(fixture, root, { recursive: true });
  const file = join(root, 'package.json');
  const manifest = JSON.parse(readFileSync(file, 'utf8'));
  delete manifest.enabledApiProposals;
  writeFileSync(file, JSON.stringify(manifest));
  const h = await launch(t, p, root);
  h.command('test.navigation.inspect');
  assert.deepEqual(await h.message(), [['blocked']]);
  await h.stop();
});
