import assert from 'node:assert/strict';
import { test } from 'node:test';
import { resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const fixture = resolve('test/secondary-fixture');
const view = { viewId: 'test.secondary', title: 'Secondary view', extensionId: 'test.secondary-fixture' };

test('Editor group exists on activation, virtual providers open documents and only HTTPS can request approval', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  h.command('test.groups');
  assert.deepEqual(await h.message(), [[true, 1, null]]);
  h.send({ type: 'document', path: p.path, active: true, text: 'fixture-fs:/example', languageId: 'plaintext', version: 1 });
  h.command('test.resources');
  assert.match((await h.next('output')).text, /\[Sidebar\] Providers registered/);
  assert.deepEqual(await h.message(), ['extension document', 'bytes', ['fixture-fs']]);
  for (const url of ['http://example.org/', 'https://secret@example.org/', 'https://example.org/']) {
    h.send({ type: 'command', id: 'test.external', args: [url] });
    const allowed = url === 'https://example.org/';
    if (allowed) {
      const request = await h.next('openExternal');
      assert.equal(request.url, url);
      h.result(request, undefined, true);
    }
    assert.equal(await h.message(), allowed);
  }
  await h.stop();
});

test('Secondary manifests, extension focus commands, toolbar actions and context keys', async t => {
  const h = await launch(t, project(t), fixture);
  assert.deepEqual((await h.next('secondaryViews')).views, [view]);
  h.command('test.openSidebar');
  const actions = [{ id: 'test.sidebarAction', title: 'New Session' }];
  assert.deepEqual((await h.next('secondaryViews')).views, [{ ...view, actions }]);
  const panel = await h.next('panel');
  assert.equal(panel.viewId, view.viewId);
  assert.equal(panel.secondary, true);
  assert.match(panel.html, /Secondary view ready/);
  h.command('test.secondary.focus');
  assert.equal((await h.next('reveal')).id, panel.id);
  h.command(actions[0].id);
  assert.equal((await h.next('message')).text, 'New session requested');
  for (const key of ['test.disabled', 'test.hidden']) {
    h.send({ type: 'command', id: 'test.hideSidebar', args: [key, true] });
    assert.deepEqual((await h.next('secondaryViews')).views, []);
    h.send({ type: 'command', id: 'test.hideSidebar', args: [key, false] });
    assert.deepEqual((await h.next('secondaryViews')).views, [{ ...view, actions }]);
  }
  h.command('workbench.action.closeAuxiliaryBar');
  assert.equal((await h.next('secondaryBar')).visible, false);
  h.command('workbench.action.toggleAuxiliaryBar');
  assert.equal((await h.next('secondaryBar')).visible, undefined);
  await h.stop();
});

test('Primary and secondary views stay visible independently and retain a live message channel', async t => {
  const h = await launch(t, project(t), fixture, resolve('test/fixture'));
  h.command('test.view.focus');
  const primary = await h.next('panel');
  assert.equal(primary.secondary, undefined);
  h.command('test.secondary.focus');
  const { id } = await h.next('panel');
  h.send({ type: 'panelFocus', id: null, sidebar: primary.id, secondary: id });
  h.send({ type: 'panelFocus', id: null, sidebar: primary.id, secondary: null });
  assert.equal((await h.next('message')).text, 'Secondary visible false');
  h.send({ type: 'panelFocus', id: null, sidebar: primary.id, secondary: id });
  assert.equal((await h.next('message')).text, 'Secondary visible true');
  h.send({ type: 'webviewMessage', id, message: { type: 'ping' } });
  assert.deepEqual((await h.next('postMessage')).message, { type: 'pong' });
  assert.equal((await h.next('message')).text, 'Secondary view connected');
  const raw = { $$vscode_array_buffer_reference$$: true, index: 0 };
  const data = { ...raw, view: { type: 2, byteOffset: 1, byteLength: 2 } };
  h.send({ type: 'webviewMessage', id, message: { type: 'binary', data }, buffers: ['AAECAw=='] });
  const response = await h.next('postMessage');
  assert.deepEqual(response.message, { data, raw });
  assert.deepEqual(response.buffers, ['AAIBAw==']);
  h.send({ type: 'panelFocus', id: null, sidebar: null, secondary: id });
  assert.equal(await h.message(), false);
  await h.stop();
});
