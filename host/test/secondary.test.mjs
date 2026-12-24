import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { test } from 'node:test';
import { resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const fixture = resolve('test/secondary-fixture');
const view = { viewId: 'test.secondary', title: 'Secondary view', extensionId: 'test.secondary-fixture',
  container: 'workbench.view.extension.test-sidebar' };

test('Toolbar actions use localized short titles and omit unsupported icons', async t => {
  const p = project(t);
  const icons = [undefined, './icon.svg', { light: 'light.svg', dark: 'dark.svg' }, '$(not-a-codicon)', 'add'];
  const commands = icons.map((icon, i) => ({
    command: 'sample.' + i, category: 'Example', title: '%title%', shortTitle: i === 0 ? '%short%' : undefined, icon,
  }));
  writeFileSync(resolve(p.dir, 'package.nls.json'), JSON.stringify({ title: 'Full label', short: { message: 'Short' } }));
  writeFileSync(resolve(p.dir, 'package.json'), JSON.stringify({
    publisher: 'test', name: 'icons', version: '1.0.0', engines: { vscode: '^1.106.0' },
    contributes: {
      commands,
      viewsContainers: { secondarySidebar: [{ id: 'sample' }] },
      views: { sample: [{ type: 'webview', id: 'sample.view', name: 'Sample' }] },
      menus: { 'view/title': commands.map(({ command }, i) => ({ command, group: 'navigation@' + i })), 'editor/context': [{ command: 'sample.0' }] },
    },
  }));
  const h = await launch(t, p, p.dir);
  const [sidebar] = (await h.next('secondaryViews')).views;
  assert.deepEqual(sidebar.actions, commands.map(({ command }, i) => ({ id: command, title: i ? 'Full label' : 'Short' })));
  assert.deepEqual(h.ready.extensions[0].commands[0], { id: 'sample.0', title: 'Example: Full label' });
  // Menus have room for the whole name. The category is only for the Command Palette.
  h.send({ type: 'document', path: p.path, version: 1, languageId: 'plaintext', text: '', active: true });
  let menu;
  while (!menu?.length) menu = (await h.next('menus')).editor;
  assert.equal(menu[0].title, 'Full label');
  await h.stop();
});

test('Editor group exists on activation, virtual providers open documents and only plain web pages can open', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  h.command('test.groups');
  assert.deepEqual(await h.message(), [[true, 1, null]]);
  h.send({ type: 'document', path: p.path, active: true, text: 'fixture-fs:/example', languageId: 'plaintext', version: 1 });
  h.command('test.resources');
  assert.match((await h.next('channelAppend')).text, /\[info\] Providers registered/);
  assert.deepEqual(await h.message(), ['extension document', 'bytes', ['fixture-fs']]);
  for (const url of ['http://example.org/', 'https://secret@example.org/', 'https://example.org/']) {
    h.send({ type: 'command', id: 'test.external', args: [url] });
    const allowed = !url.includes('secret');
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
  assert.equal((await h.next('showViews')).id, view.container);
  h.send({ type: 'showContributedView', viewId: view.viewId, extensionId: view.extensionId, tree: false });
  const actions = [
    { id: 'test.sidebarHistory', title: 'Session History', iconId: 'history', icon: '\uea82' },
    { id: 'test.sidebarAction', title: 'New Session', iconId: 'add', icon: '\uea60' },
  ];
  assert.deepEqual((await h.next('secondaryViews')).views, [{ ...view, actions }]);
  const panel = await h.next('panel');
  assert.equal(panel.viewId, view.viewId);
  assert.equal(panel.secondary, true);
  assert.match(panel.html, /Secondary view ready/);
  h.command('test.secondary.focus');
  assert.equal((await h.next('reveal')).id, panel.id);
  h.command(actions[0].id);
  assert.equal((await h.next('message')).text, 'Session history requested');
  h.command(actions[1].id);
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

test('WebviewView.show respects preserveFocus and a replacement provider owns the next view', async t => {
  const h = await launch(t, project(t), fixture);
  h.command('test.secondary.focus');
  const { id } = await h.next('panel');
  for (const preserveFocus of [true, false]) {
    h.send({ type: 'command', id: 'test.showSecondary', args: [preserveFocus] });
    assert.deepEqual(await h.next('reveal'), { type: 'reveal', id, preserveFocus });
  }
  h.send({ type: 'dispose', id });
  h.command('test.replaceSecondary');
  assert.equal((await h.next('message')).text, 'Replaced');
  h.command('test.secondary.focus');
  const replacement = await h.next('panel');
  assert.notEqual(replacement.id, id);
  assert.equal(replacement.preserveFocus, true);
  assert.equal(replacement.html, '<p>Replacement</p>');
  await h.stop();
});

test('Webview view title, description and badge snapshots update without reloading the page', async t => {
  const h = await launch(t, project(t), fixture);
  h.command('test.secondary.focus');
  const { id, title } = await h.next('panel');
  const update = (...args) => h.send({ type: 'command', id: 'test.setViewBadge', args });
  const initial = {
    type: 'viewMetadata', id, title, description: 'Workspace', badge: { value: 3, tooltip: '3 pending items' },
  };
  assert.deepEqual(await h.next('viewMetadata'), initial);
  update(7, '7 pending items', 'Updated', 'Inbox');
  const changed = { ...initial, description: 'Updated' };
  assert.deepEqual(await h.next('viewMetadata'), changed);
  changed.badge = { value: 7, tooltip: '7 pending items' };
  assert.deepEqual(await h.next('viewMetadata'), changed);
  changed.title = 'Inbox';
  assert.deepEqual(await h.next('viewMetadata'), changed);
  update();
  assert.deepEqual(await h.next('viewMetadata'), { ...changed, description: null });
  const cleared = { ...initial, description: null, badge: null };
  assert.deepEqual(await h.next('viewMetadata'), { ...cleared, title: 'Inbox' });
  update(null, null, null, null);
  assert.deepEqual(await h.next('viewMetadata'), cleared);
  update(0, 123);
  assert.deepEqual(await h.next('viewMetadata'), { ...cleared, badge: { value: 0, tooltip: '' } });
  update(-1);
  assert.deepEqual(await h.next('viewMetadata'), cleared);
  h.send({ type: 'webviewMessage', id, message: { type: 'ping' } });
  assert.deepEqual(await h.next('postMessage'), { type: 'postMessage', id, message: { type: 'pong' } });

  // Any extra panel event triggered by a setter would still be in the queue.
  h.send({ type: 'dispose', id });
  h.command('test.secondary.focus');
  const reopened = await h.next('panel');
  assert.notEqual(reopened.id, id);
  assert.deepEqual(await h.next('viewMetadata'), { ...initial, id: reopened.id });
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

test('contributed font icons and aliases resolve across extensions, ignoring cycles and escaping paths', async t => {
  const p = project(t);
  const ids = ['sample-alias', 'sample-font', 'sample-cycle', 'sample-escape', 'sample-built-in'];
  const commands = ids.map(id => ({ command: id, title: id, icon: '$(' + id + ')' }));
  const manifest = { publisher: 'test', name: 'icons', version: '1.0.0', engines: { vscode: '^1.106.0' } };
  writeFileSync(resolve(p.dir, 'package.json'), JSON.stringify({ ...manifest, contributes: {
    commands,
    viewsContainers: { secondarySidebar: [{ id: 'sample' }] },
    views: { sample: [{ type: 'webview', id: 'sample.view', name: 'Sample' }] },
    menus: { 'view/title': commands.map(({ command }, i) => ({ command, group: 'navigation@' + i })) },
    icons: { 'sample-alias': { description: 'Alias', default: 'sample-font' } },
  } }));
  const icon = value => ({ description: 'Example', default: value });
  writeFileSync(resolve(p.root, 'package.json'), JSON.stringify({ ...manifest, name: 'other', contributes: {
    icons: {
      'sample-font': icon({ fontPath: 'icons.ttf', fontCharacter: '\\ea60' }),
      'sample-cycle': icon('sample-cycle'),
      'sample-escape': icon({ fontPath: '../test.ttf', fontCharacter: 'x' }),
      'sample-built-in': icon('add'),
    },
  } }));
  const h = await launch(t, p, resolve('test/ui-native-fixture'), p.dir, p.root);
  const [sidebar] = (await h.next('secondaryViews')).views;
  assert.deepEqual(sidebar.actions.map(a => a.iconId), ['sample-alias', 'sample-font', undefined, undefined, 'sample-built-in']);
  assert.equal(sidebar.actions[4].icon, '\uea60');
  assert.deepEqual(h.ready.icons.find(i => i.id === 'sample-font'), { id: 'sample-font', root: 2, path: 'icons.ttf', character: '\\ea60' });
  h.send({ type: 'command', id: 'uiTest.status', args: ['$(sample-alias) Status'] });
  assert.equal((await h.next('status')).iconId, 'sample-alias');
  await h.stop();
});
