import assert from 'node:assert/strict';
import { mkdirSync, symlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

const owner = 'gpui.markdown-language-features';
const viewType = 'markdown.preview';
const pos = line => ({ line, character: 0 });

async function fixture(t, settings = {}) {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_MARKDOWN: '1' };
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  const h = await launch(t, p);
  let version = 0;
  function edit(name, text, active = true) {
    const doc = {
      type: 'document', path: join(p.root, name), version: ++version, languageId: 'markdown',
      text, dirty: true, active, anchor: pos(0), activePosition: pos(0),
    };
    h.send(doc);
    return doc;
  }
  return { h, edit, root: p.root, dir: p.dir };
}

// A title or options change can publish the previous HTML again. Only the
// first event has placement, only the newly rendered page has a new version.
async function page(h, previous) {
  const first = await h.next('panel');
  for (let panel = first; ; panel = await h.next('panel')) {
    assert.equal(panel.viewType, viewType);
    assert.equal(panel.id, previous?.id ?? first.id);
    const config = panel.html.match(/data-preview="([^"]+)"/)?.[1];
    if (!config) continue;
    const state = JSON.parse(config.replaceAll('&quot;', '"').replaceAll('&amp;', '&'));
    if (state.version === previous?.state.version) continue;
    const send = (type, data = {}) => h.send({
      type: 'webviewMessage', id: panel.id, message: { type, version: state.version, ...data },
    });
    send('ready');
    return { ...panel, first, state, send };
  }
}

test('built-in preview commands appear in Markdown menus and open a live side panel', async t => {
  const { h, edit, root } = await fixture(t, { 'markdown.preview.breaks': true });
  assert.deepEqual(h.ready.extensions, []);
  const side = 'markdown.showPreviewToSide';
  assert.ok(h.ready.builtinCommands.some(c => c.id === side && c.title.startsWith('Markdown: ')));
  assert.equal((await h.next('menus')).palette[side], 0);
  const doc = edit('intro.md', '# Draft\n\nFirst\nSecond');
  const menus = await h.next('menus');
  assert.ok(menus.palette[side]);
  assert.ok(menus.title.some(item => item.id === side));
  const mod = process.platform === 'darwin' ? 'cmd' : 'ctrl';
  assert.ok(menus.bindings.some(b => b.id === side && b.key === mod + '-k v' && b.enabled));
  h.send({ type: 'editorTitleCommand', command: side, groupId: 1, mask: 1, resource: doc.path });
  const preview = await page(h);
  assert.equal(preview.first.column, -2);
  assert.equal(preview.enableScripts, true);
  assert.deepEqual(preview.roots, [root]);
  assert.equal(preview.serializer, owner);
  assert.equal(preview.state.source, fileUri(doc.path));
  assert.equal(preview.state.locked, false);
  assert.match(preview.html, /First<br>\s*Second/);
  h.send({ type: 'panelFocus', id: null, editors: [null, preview.id] });
  h.send({ type: 'selection', path: doc.path, version: doc.version, anchor: pos(2), activePosition: pos(2) });
  const scroll = await h.next('postMessage');
  assert.equal(scroll.id, preview.id);
  assert.deepEqual(scroll.message, { type: 'scroll', line: 2, version: preview.state.version });
  edit('intro.md', '# Updated');
  const updated = await page(h, preview);
  assert.match(updated.html, /<h1 [^>]*>Updated<\/h1>/);
  assert.equal(updated.first.column, undefined);
  h.send({ type: 'dispose', id: preview.id });
  await h.stop();
});

test('an unlocked preview follows Markdown editors and locking keeps the original buffer live', async t => {
  const { h, edit } = await fixture(t);
  edit('first.md', '# First');
  h.command('markdown.showPreviewToSide');
  const first = await page(h);
  const focus = id => h.send({ type: 'panelFocus', id, editors: [null, first.id] });
  focus(null);
  const doc = edit('second.md', '# Second');
  const second = await page(h, first);
  assert.equal(second.state.source, fileUri(doc.path));
  assert.match(second.title, /second\.md/);
  focus(first.id);
  h.command('markdown.preview.toggleLock');
  const locked = await page(h, second);
  assert.equal(locked.state.locked, true);
  focus(null);
  edit('third.md', '# Third');
  edit('second.md', '# Unfocused edit', false);
  const changed = await page(h, locked);
  assert.equal(changed.state.source, fileUri(doc.path));
  assert.match(changed.html, /Unfocused edit/);
  focus(first.id);
  h.command('markdown.preview.refresh');
  const refreshed = await page(h, changed);
  assert.equal(refreshed.state.locked, true);
  assert.match(refreshed.html, /Unfocused edit/);
  await h.stop();
});

test('a locked side preview is reused and exposes source commands only while focused', async t => {
  const { h, edit } = await fixture(t);
  const doc = edit('guide.md', '# Title');
  assert.equal((await h.next('menus')).palette['markdown.showSource'], 0);
  h.command('markdown.showLockedPreviewToSide');
  const preview = await page(h);
  assert.equal(preview.state.locked, true);
  h.send({ type: 'panelFocus', id: null, editors: [null, preview.id] });
  h.command('markdown.showLockedPreviewToSide');
  assert.equal((await h.next('reveal')).id, preview.id);
  h.send({ type: 'blur' });
  h.send({ type: 'panelFocus', id: preview.id, editors: [null, preview.id] });
  let menus;
  do { menus = await h.next('menus'); } while (menus.path || !menus.palette['markdown.showSource']);
  assert.ok(menus.palette['markdown.preview.toggleLock']);
  assert.equal(menus.palette['markdown.showPreviewToSide'], 0);
  assert.equal(menus.panel, preview.id);
  const click = panel => h.send({
    type: 'editorTitleCommand', command: 'markdown.preview.toggleLock', panel, groupId: 2, mask: 1 << 12,
  });
  click('stale-preview');
  click(preview.id);
  const unlocked = await page(h, preview);
  assert.equal(unlocked.state.locked, false);
  h.command('markdown.togglePreview');
  const request = await h.next('open');
  assert.equal(request.path, doc.path);
  assert.equal(request.column, 0);
  h.send(doc);
  h.result(request);
  assert.doesNotMatch(await h.stop(), /Canceled: Canceled/);
});

test('preview image resolution stays inside workspace roots and clicks require a current page and target index', async t => {
  const { h, edit, root, dir } = await fixture(t);
  writeFileSync(join(root, 'local one.png'), '');
  writeFileSync(join(dir, 'outside.png'), '');
  writeFileSync(join(dir, 'outside.md'), '# Outside');
  if (process.platform !== 'win32') symlinkSync(join(dir, 'outside.png'), join(root, 'alias.png'));
  edit('guide.md', '[old](https://example.org/old)');
  h.command('markdown.showPreview');
  const first = await page(h);
  edit('guide.md', [
    '![safe](local%20one.png) ![outside](../outside.png) ![alias](alias.png)',
    '[no](https://example.org/no) [yes](https://example.org/yes)',
    '[outside](../outside.md) [read](chapter.md#section)',
  ].join('\n\n'));
  const current = await page(h, first);
  assert.equal(current.html.match(/<img /g)?.length, 1);
  assert.match(current.html, /<img src="(?:vscode-resource:\/\/local|https:\/\/vscode-resource\.local)\/[^"]*\/local%20one\.png"/);
  first.send('open', { index: 0 });
  current.send('open', { index: -1, href: 'https://example.org/no' });
  current.send('open', { index: 1 });
  const external = await h.next('openExternal');
  assert.equal(external.url, 'https://example.org/yes');
  h.result(external, false, false);
  const target = edit('chapter.md', '# Title\n\n## Section\n', false);
  current.send('open', { index: 2 });
  current.send('open', { index: 3 });
  const request = await h.next('open');
  assert.equal(request.path, target.path);
  h.send({ ...target, active: true });
  h.result(request);
  const selection = await h.next('selection');
  assert.equal(selection.path, target.path);
  assert.equal(selection.anchor.line, 2);
  await h.stop();
});

test('preview restoration uses current unsaved content and double-click reveals its source line', async t => {
  const { h, edit } = await fixture(t);
  const doc = edit('restore.md', '# Draft\n\nLive\n\nText');
  writeFileSync(doc.path, '# Saved');
  const state = { source: fileUri(doc.path), line: 2, locked: true };
  const draft = { id: 'old', title: 'Preview restore.md', viewType, owner, column: 1, active: false, state: JSON.stringify(state) };
  h.send({ type: 'restoreWebviews', panels: [draft] });
  const restored = await page(h);
  assert.equal(restored.first.restoredFrom, draft.id);
  assert.equal(restored.first.column, 1);
  assert.equal(restored.first.background, true);
  assert.equal(restored.state.locked, true);
  assert.equal(restored.state.line, 2);
  assert.match(restored.html, />Draft<\/h1>/);
  assert.equal((await h.next('webviewRestored')).id, restored.id);
  h.send({ type: 'blur' });
  h.send({ type: 'panelFocus', id: restored.id, editors: [null, restored.id] });
  restored.send('reveal', { line: 4 });
  const request = await h.next('open');
  assert.equal(request.path, doc.path);
  h.send(doc);
  h.result(request);
  assert.deepEqual((await h.next('selection')).anchor, pos(4));
  await h.stop();
});

test('restoring a preview cannot reopen an outside file, even through a workspace link', async t => {
  const { h, root, dir } = await fixture(t);
  const path = join(dir, 'outside.md');
  writeFileSync(path, '# Outside');
  const sources = [fileUri(path), 'https://example.org/guide.md'];
  if (process.platform !== 'win32') {
    const alias = join(root, 'alias.md');
    symlinkSync(path, alias);
    sources.push(fileUri(alias));
  }
  for (const [index, source] of sources.entries()) {
    const id = 'outside-' + index;
    const state = JSON.stringify({ source, line: 0, locked: false });
    h.send({ type: 'restoreWebviews', panels: [{ id, title: 'Old', viewType, owner, column: 0, active: true, state }] });
    const result = await h.next('webviewRestored');
    assert.equal(result.from, id);
    assert.equal(result.disposed, true);
  }
  await h.stop();
});
