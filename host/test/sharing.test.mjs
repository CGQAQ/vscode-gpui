import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

const fixture = 'test/sharing-fixture';
const share = 'workbench.action.share';
const position = character => ({ line: 0, character });
async function setup(t, settings) {
  const p = project(t);
  if (settings) {
    mkdirSync(join(p.root, '.vscode'));
    writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  }
  const h = await launch(t, p, fixture);
  const external = (href, allow = true, side = false) =>
    h.send({ type: 'command', id: 'fixture.external', args: [href, allow, side] });
  const doc = { type: 'document', active: true, version: 1, path: p.path, text: '🐈text',
    languageId: 'javascript', explicitLanguage: true, anchor: position(5), activePosition: position(0) };
  return { h, external, doc };
}

test('Share matches selectors, sorts providers and confirms clipboard and browser operations separately', async t => {
  const { h, doc } = await setup(t);
  assert.ok(h.ready.builtinCommands.some(c => c.id === share));
  assert.equal((await h.next('menus')).palette[share], 0);
  h.command('fixture.register');
  assert.equal(await h.message(), 'registered');
  assert.equal((await h.next('menus')).palette[share], 0xffffffff);
  h.send(doc);
  h.command(share);
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(i => i.description), ['text', 'link']);
  h.result(pick, pick.items[1].handle);
  assert.deepEqual(await h.message(), [fileUri(doc.path), 0, 5]);
  const write = await h.next('clipboard');
  assert.equal(write.operation, 'write');
  assert.equal(write.text, 'https://example.org/share');
  h.result(write);
  const modal = await h.next('modalMessage');
  assert.equal(modal.detail, write.text);
  assert.equal(modal.buttons[0].label, 'Open Link');
  h.result(modal, modal.buttons[0].handle);
  const browser = await h.next('openExternal');
  assert.equal(browser.url, write.text);
  h.result(browser, false, false);
  // A workspace folder only matches the file selector. Extension commands
  // still require a choice before a single provider receives the resource.
  h.send({ type: 'blur' });
  h.command('fixture.share');
  const confirm = await h.next('pick');
  assert.equal(confirm.items.length, 1);
  h.result(confirm, confirm.items[0].handle);
  const text = await h.next('clipboard');
  assert.match(text.text, /^command:do-not-run/);
  h.result(text);
  const done = await h.next('modalMessage');
  assert.deepEqual(done.buttons, []);
  h.result(done, undefined, false);
  await h.stop();
});

test('stale selections cancel pending providers and disposal invalidates outstanding pickers', async t => {
  const { h, doc } = await setup(t);
  h.command('fixture.register');
  await h.message();
  h.send({ ...doc, activePosition: position(2) });
  h.command(share);
  const pick = await h.next('pick');
  h.result(pick, pick.items[0].handle);
  assert.equal(await h.message(), 'pending');
  h.send({ type: 'selection', path: doc.path, anchor: position(0), activePosition: position(1) });
  assert.equal(await h.message(), 'canceled');
  h.command(share);
  const stale = await h.next('pick');
  h.command('fixture.remove');
  assert.equal((await h.next('dismissPick')).requestId, stale.requestId);
  h.result(stale, stale.items[0].handle);
  h.command(share);
  assert.match((await h.next('message')).text, /No share provider/);
  assert.ok(!h.pendingTypes().includes('clipboard'));
  await h.stop();
});

test('document link activates a preferred opener and forwards original URI and side column', async t => {
  const { h, doc } = await setup(t);
  const href = 'https://example.org/open?q=1';
  h.send({ ...doc, text: href });
  h.send({ type: 'documentLinks', path: doc.path, version: doc.version, session: 1 });
  assert.equal((await h.next('documentLinks')).items.length, 1);
  h.send({ type: 'runDocumentLink', path: doc.path, session: 1, index: 0, beside: true });
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(i => i.label), ['Open main', 'Open in Default Browser']);
  h.result(pick, 0);
  assert.deepEqual(await h.message(), { id: 'main', href, source: href, column: -2 });
  await h.stop();
});

test('external URI priorities, explicit opener, virtual target, default HTTPS approval and rejected command target', async t => {
  const { h, external } = await setup(t);
  const target = 'https://example.org/';
  external(target + 'tie');
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(i => i.label), ['Open main', 'Open secondary', 'Open in Default Browser']);
  h.result(pick, 1);
  assert.equal((await h.message()).id, 'secondary');
  assert.equal(await h.message(), true);
  external(target, 'secondary');
  const explicit = await h.next('pick');
  assert.equal(explicit.items[0].label, 'Open secondary');
  h.result(explicit, undefined, false);
  assert.equal(await h.message(), false);
  external(target + 'target', true, true);
  h.result(await h.next('pick'), 0);
  const virtual = await h.next('virtualDocument');
  assert.equal(virtual.uri, 'preview:/test');
  assert.equal(virtual.column, -2);
  h.result(virtual);
  assert.equal(await h.message(), true);
  external(target + 'unsafe');
  h.result(await h.next('pick'), 0);
  assert.equal(await h.message(), false);
  for (const [href, allowed] of [[target, false], [target, 'default'], [target + 'none', true]]) {
    external(href, allowed);
    const prompt = await h.next('openExternal');
    assert.equal(prompt.url, href);
    h.result(prompt, false, false);
    assert.equal(await h.message(), false);
  }
  external('https://secret@example.org/');
  assert.equal(await h.message(), false);
  external('http://example.org/', false);
  assert.equal(await h.message(), false);
  external('http://example.org/');
  const http = await h.next('pick');
  assert.deepEqual(http.items.map(i => i.label), ['Open main']);
  h.result(http, 0);
  assert.equal((await h.message()).column, -1);
  assert.equal(await h.message(), true);
  await h.stop();
});

test('URL glob settings select handlers and unregister cancels active opener calls', async t => {
  const { h, external } = await setup(t, { 'workbench.externalUriOpeners': { 'https://*.example.org': 'secondary' } });
  external('https://foo.example.org/path');
  const pick = await h.next('pick');
  assert.equal(pick.items[0].label, 'Open secondary');
  h.result(pick, 0);
  assert.equal((await h.message()).id, 'secondary');
  assert.equal(await h.message(), true);
  external('https://example.net/wait-open');
  h.result(await h.next('pick'), 0);
  assert.equal(await h.message(), 'pending');
  h.command('fixture.dispose');
  assert.deepEqual(new Set([await h.message(), await h.message()]), new Set(['canceled', false]));
  await h.stop();
});

test('document invalidation cancels opener probing without a fallback prompt', async t => {
  const { h, doc } = await setup(t);
  h.send({ ...doc, text: 'https://example.org/wait' });
  h.send({ type: 'documentLinks', path: doc.path, version: doc.version, session: 1 });
  await h.next('documentLinks');
  h.send({ type: 'runDocumentLink', path: doc.path, session: 1, index: 0 });
  assert.equal(await h.message(), 'pending');
  h.send({ type: 'dismissDocumentLinks', path: doc.path, session: 1 });
  assert.equal(await h.message(), 'canceled');
  assert.ok(!h.pendingTypes().includes('openExternal'));
  await h.stop();
});
