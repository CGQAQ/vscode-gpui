import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';
import test from 'node:test';
import { fileUri, fsPath, launch, project } from './helpers.mjs';

const owner = 'vscode.markdown-language-features';
const viewType = 'markdown.preview';
const staticType = 'vscode.markdown.preview.editor';
const pos = line => ({ line, character: 0 });
const media = fsPath(resolve('dist/markdown'));

async function fixture(t, { settings = {}, files = {} } = {}, ...extensions) {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_MARKDOWN: '1' };
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  for (const [name, text] of Object.entries(files)) writeFileSync(join(p.root, name), text);
  const h = await launch(t, p, ...extensions);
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

const attribute = (html, name) => html.match(new RegExp(`${name}="([^"]*)"`))[1]
  .replaceAll('&quot;', '"').replaceAll('&#39;', '\'').replaceAll('&lt;', '<').replaceAll('&gt;', '>').replaceAll('&amp;', '&');

// The place of a panel comes with its first event, before there is a page.
async function page(h, previous) {
  let first;
  for (;;) {
    const panel = await h.next('panel');
    first ??= panel;
    assert.equal(panel.id, previous?.id ?? first.id);
    if (!panel.html.includes('data-settings=') || panel.html === previous?.html) continue;
    const settings = JSON.parse(attribute(panel.html, 'data-settings'));
    const send = (type, data) => h.send({
      type: 'webviewMessage', id: panel.id, message: { type, source: settings.source, ...data },
    });
    return {
      ...panel, first, settings, send, state: JSON.parse(attribute(panel.html, 'data-state')),
      body: attribute(panel.html, 'data-initial-md-content'), policy: attribute(panel.html, 'Content-Security-Policy" content'),
    };
  }
}

async function posted(h, type) {
  for (;;) {
    const { message } = await h.next('postMessage');
    if (message.type === type) return message;
  }
}

test('built-in preview commands appear in Markdown menus and open a live side panel', async t => {
  const { h, edit, root } = await fixture(t, { settings: { 'markdown.preview.breaks': true } });
  assert.deepEqual(h.ready.extensions, []);
  const side = 'markdown.showPreviewToSide';
  assert.ok(h.ready.builtinCommands.some(c => c.id === side && c.title.startsWith('Markdown: ')));
  assert.equal((await h.next('menus')).palette[side], 0);
  const doc = edit('intro.md', '# Draft\n\nFirst\nSecond');
  const menus = await h.next('menus');
  assert.ok(menus.palette[side]);
  assert.deepEqual(menus.title.filter(item => item.group === 'navigation').map(item => item.id), [side, 'markdown.reopenAsPreview']);
  const mod = process.platform === 'darwin' ? 'cmd' : 'ctrl';
  assert.ok(menus.bindings.some(b => b.id === side && b.key === mod + '-k v' && (b.enabled || b.open)));
  h.send({ type: 'editorTitleCommand', command: side, groupId: 1, mask: 1, resource: doc.path });
  const preview = await page(h);
  assert.equal(preview.first.column, -2);
  assert.equal(preview.viewType, viewType);
  assert.equal(preview.enableScripts, true);
  assert.equal(preview.find, true);
  assert.deepEqual(preview.roots.map(fsPath).sort(), [media, root].sort());
  assert.equal(preview.serializer, owner);
  assert.equal(preview.settings.source, fileUri(doc.path));
  assert.equal(preview.state.locked, false);
  assert.match(preview.body, /First<br>\s*Second/);
  assert.match(preview.policy, /^default-src 'none'; img-src 'self' \S+ https: data:;.* script-src 'nonce-[\w-]+';/);
  const { picture } = await h.next('panelIcon');
  assert.deepEqual(picture.map(path => basename(path)), ['preview-light.svg', 'preview-dark.svg']);
  h.send({ type: 'panelFocus', id: null, editors: [null, preview.id] });
  h.send({ type: 'selection', path: doc.path, version: doc.version, anchor: pos(2), activePosition: pos(2) });
  assert.deepEqual(await posted(h, 'onDidChangeTextEditorSelection'),
    { type: 'onDidChangeTextEditorSelection', line: 2, source: preview.settings.source });
  // A visible page keeps its state and takes only the new content.
  edit('intro.md', '# Updated');
  assert.match((await posted(h, 'updateContent')).content, /<h1 [^>]*>Updated<\/h1>/);
  h.send({ type: 'dispose', id: preview.id });
  await h.stop();
});

test('formulas have styles, names from the settings and an own switch', async t => {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_MARKDOWN: '1', CODE_GPUI_BUILTIN_EXTENSIONS: 'markdown-math' };
  mkdirSync(join(p.root, '.vscode'));
  const set = enabled => writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify({ 'markdown.math.enabled': enabled, 'markdown.math.macros': { '\\half': '\\frac{1}{2}' } }));
  set(true);
  const h = await launch(t, p);
  h.send({ type: 'document', path: join(p.root, 'a.md'), version: 1, languageId: 'markdown', text: 'One $\\half$ and $5 or $10.', dirty: true, active: true, anchor: pos(0), activePosition: pos(0) });
  h.command('markdown.showPreviewToSide');
  const first = await page(h);
  assert.match(first.body, /One <span class="tex"><math .*<mfrac><mn>1<\/mn><mn>2<\/mn><\/mfrac>.* and \$5 or \$10\./);
  assert.match(first.html, /<link [^>]*href="[^"]*markdown-math[^"]*math\.css"/);
  assert.match(first.policy, /style-src [^;]*'unsafe-inline'/);
  set(false);
  assert.match((await page(h, first)).body, /One \$\\half\$ and/);
  await h.stop();
});

test('diagrams have a script, and a menu that opens a tab with one of them', async t => {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_MARKDOWN: '1', CODE_GPUI_BUILTIN_EXTENSIONS: 'mermaid-markdown-features' };
  const h = await launch(t, p);
  h.send({ type: 'document', path: join(p.root, 'a.md'), version: 1, languageId: 'markdown', text: '```mermaid\nA<br>B\n```\n\n:::mermaid\npie\n:::\n\n```js\nmermaid\n```', dirty: true, active: true, anchor: pos(0), activePosition: pos(0) });
  h.command('markdown.showPreviewToSide');
  const first = await page(h);
  assert.equal(first.body.match(/<div class="mermaid">/g).length, 2);
  assert.match(first.body, /<div class="mermaid">A&lt;br&gt;B<\/div>/);
  assert.match(first.html, /<script [^>]*src="[^"]*mermaid-markdown-features[^"]*markdown-preview\.js"/);
  const menu = async (id, context) => {
    h.send({ type: 'pageMenu', id, panel: first.id, context });
    return (await h.next('pageMenu')).items.map(({ id, title }) => [id, title]);
  };
  const context = { webviewSection: 'mermaid', mermaidSource: 'pie\n"<a>": 1', preventDefaultContextMenuItems: true };
  const [open, copy] = await menu(1, context);
  assert.deepEqual([open[1], copy[1]], ['Open Diagram in Editor', 'Copy Diagram Source']);
  // The tab can open again after somebody has closed it.
  for (const round of [1, 2]) {
    h.send({ type: 'pageCommand', id: 1, command: open[0] });
    let tab;
    do tab = await h.next('panel'); while (!tab.html);
    assert.equal(tab.viewType, 'vscode.mermaid-markdown-features.preview');
    assert.match(tab.html, /&lt;a&gt;/);
    assert.notEqual(tab.id, first.id);
    h.send({ type: 'dispose', id: tab.id });
  }
  assert.deepEqual(await menu(2, { preventDefaultContextMenuItems: true }), []);
  await h.stop();
});

test('an unlocked preview follows Markdown editors and a locked one keeps its file', async t => {
  const { h, edit } = await fixture(t);
  edit('first.md', '# First');
  h.command('markdown.showPreviewToSide');
  const first = await page(h);
  const focus = id => h.send({ type: 'panelFocus', id, editors: [null, first.id] });
  focus(null);
  const doc = edit('second.md', '# Second');
  const second = await page(h, first);
  assert.equal(second.settings.source, fileUri(doc.path));
  assert.match(second.title, /second\.md/);
  h.send({ type: 'blur' });
  focus(first.id);
  h.command('markdown.preview.toggleLock');
  let locked;
  do { locked = await h.next('panel'); } while (!locked.title.startsWith('[Preview]'));
  focus(null);
  edit('third.md', '# Third');
  edit('second.md', '# In the background', false);
  assert.match((await posted(h, 'updateContent')).content, /In the background/);
  h.send({ type: 'blur' });
  focus(first.id);
  h.command('markdown.preview.refresh');
  const refreshed = await page(h, second);
  assert.equal(refreshed.state.locked, true);
  assert.match(refreshed.body, /In the background/);
  await h.stop();
});

test('a locked side preview is one more preview and has the commands of a page while it is focused', async t => {
  const { h, edit } = await fixture(t);
  const doc = edit('guide.md', '# Title');
  assert.equal((await h.next('menus')).palette['markdown.showSource'], 0);
  h.command('markdown.showLockedPreviewToSide');
  const preview = await page(h);
  assert.equal(preview.state.locked, true);
  h.send({ type: 'panelFocus', id: null, editors: [null, preview.id] });
  h.command('markdown.showLockedPreviewToSide');
  assert.equal((await h.next('reveal')).id, preview.id);
  h.command('markdown.showPreviewToSide');
  const other = await page(h);
  assert.notEqual(other.id, preview.id);
  h.send({ type: 'blur' });
  h.send({ type: 'panelFocus', id: preview.id, editors: [null, preview.id] });
  let menus;
  do { menus = await h.next('menus'); } while (menus.path || !menus.palette['markdown.showSource']);
  assert.ok(menus.palette['markdown.preview.toggleLock']);
  assert.equal(menus.palette['markdown.showPreviewToSide'], 0);
  assert.equal(menus.palette['markdown.reopenAsSource'], 0);
  assert.equal(menus.panel, preview.id);
  assert.deepEqual(menus.title.map(item => item.id), ['markdown.showSource',
    'markdown.showPreviewSecuritySelector', 'markdown.preview.refresh', 'markdown.preview.toggleLock']);
  const click = panel => h.send({
    type: 'editorTitleCommand', command: 'markdown.preview.toggleLock', panel, groupId: 2, mask: 1 << 12,
  });
  click('stale-preview');
  click(preview.id);
  let unlocked;
  do { unlocked = await h.next('panel'); } while (unlocked.id !== preview.id || unlocked.title.startsWith('[Preview]'));
  h.command('markdown.showSource');
  const request = await h.next('open');
  assert.equal(request.path, doc.path);
  h.send(doc);
  h.result(request);
  assert.doesNotMatch(await h.stop(), /Canceled: Canceled/);
});

test('settings, styles, scripts and plugins shape the page', async t => {
  const extension = resolve('test/markdown-preview-fixture');
  const { h, edit, root } = await fixture(t, {
    files: { 'my.css': 'h1 { color: red }' },
    settings: {
      'markdown.styles': ['my.css', 'https://example.org/style.css'], 'markdown.preview.fontSize': 20,
      'markdown.preview.lineHeight': 2, 'markdown.preview.fontFamily': 'Georgia, "Times New Roman"',
      'markdown.preview.typographer': true, 'markdown.preview.linkify': false,
      'markdown.preview.markEditorSelection': false, 'markdown.preview.doubleClickToSwitchToEditor': false,
      'markdown.preview.scrollEditorWithPreview': false, 'markdown.preview.scrollPreviewWithEditor': false,
    },
  }, extension);
  edit('look.md', '# "Quoted" :shout:\n\nhttps://example.org\n\n```js\nconst a = "x"; // note\n```\n\n[in](#draft) [out](b.md)');
  h.command('markdown.showPreview');
  const { html, body, settings, roots } = await page(h);
  assert.match(body, /“Quoted” HEY/);
  assert.match(body, /<p [^>]*>https:\/\/example\.org<\/p>/);
  assert.match(body, /<span class="hljs-keyword">const<\/span>.*<span class="hljs-string">/);
  assert.match(body, /<span class="hljs-comment">\/\/ note/);
  assert.match(attribute(html, 'html style'), /--markdown-font-family: Georgia, "Times New Roman"; --markdown-font-size: 20px; --markdown-line-height: 2;/);
  assert.match(html, /class="code-user-style" data-source="my\.css" href="[^"]*\/project\/my\.css"/);
  assert.match(html, /data-source="https:\/\/example\.org\/style\.css" href="https:\/\/example\.org\/style\.css"/);
  assert.match(html, /<link rel="stylesheet" type="text\/css" href="[^"]*\/markdown-preview-fixture\/look\.css">/);
  assert.match(html, /<script async[^>]*\/markdown-preview-fixture\/look\.js"\s+nonce="[\w-]+"/);
  assert.doesNotMatch(html, /<body class="[^"]*showEditorSelection/);
  assert.deepEqual([settings.doubleClickToSwitchToEditor, settings.scrollEditorWithPreview, settings.scrollPreviewWithEditor],
    [false, false, false]);
  assert.deepEqual(roots.map(fsPath).sort(), [media, root, fsPath(extension)].sort());
  await h.stop();
});

test('only the question about security allows scripts, and it is kept for the folder', async t => {
  const { h, edit } = await fixture(t);
  edit('risky.md', '# Page\n\n<script>alert(1)</script>\n\n![a](http://example.org/a.png)');
  h.command('markdown.showPreview');
  const strict = await page(h);
  assert.doesNotMatch(strict.policy, /http:|unsafe-eval/);
  assert.equal(strict.settings.disableSecurityWarnings, false);
  async function choose(label, previous) {
    // A button in the page asks in the same way as the command.
    previous.send('showPreviewSecuritySelector');
    const pick = await h.next('pick');
    assert.equal(pick.placeholder, 'Select security settings for Markdown previews in this workspace');
    assert.equal(pick.items.length, 6);
    h.result(pick, pick.items.find(item => item.label.endsWith(label)).handle);
    return page(h, previous);
  }
  const local = await choose('Allow insecure local content', strict);
  assert.match(local.policy, /img-src 'self' \S+ https: data: http:\/\/localhost:\* http:\/\/127\.0\.0\.1:\*;/);
  const insecure = await choose('Allow insecure content', local);
  assert.match(insecure.policy, /img-src 'self' \S+ http: https: data:;.* script-src 'nonce-/);
  assert.equal((await choose('Disable', insecure)).policy, '');
  await h.stop();
});

test('links lead to headings, files and pages, but only to addresses a page may name', async t => {
  const files = { 'chapter.md': '# Title\n\n## Section\n' };
  const { h, edit } = await fixture(t, { files });
  const target = edit('chapter.md', files['chapter.md'], false);
  edit('guide.md', '[read](chapter.md#section)');
  h.command('markdown.showPreview');
  const guide = await page(h);
  const link = href => h.send({ type: 'webviewLink', id: guide.id, href });
  for (const href of ['file:///etc/passwd', 'command:workbench.action.files.save', 'javascript:alert(1)', 'data:text/html,x']) link(href);
  link('https://example.org/yes?a=%20b');
  const external = await h.next('openExternal');
  assert.equal(external.url, 'https://example.org/yes?a=%20b');
  assert.equal(external.clicked, true);
  h.result(external, false, false);
  link('http://example.org/plain');
  const plain = await h.next('openExternal');
  assert.equal(plain.url, 'http://example.org/plain');
  h.result(plain, false, false);
  link('mailto:me@example.org');
  const mail = await h.next('openExternal');
  assert.equal(mail.url, 'mailto:me@example.org');
  h.result(mail, false, false);
  // A link to another Markdown file shows that file in the same preview.
  guide.send('openLink', { href: 'chapter.md#section' });
  const chapter = await page(h, guide);
  assert.equal(chapter.settings.source, fileUri(target.path));
  assert.equal(chapter.settings.fragment, 'section');
  assert.match(chapter.body, /<h2 [^>]*id="section"/);
  await h.stop();
});

test('links to Markdown files can open an editor instead', async t => {
  const files = { 'chapter.md': '# Title\n\n## Section\n' };
  const { h, edit } = await fixture(t, { files, settings: { 'markdown.preview.openMarkdownLinks': 'inEditor' } });
  const target = edit('chapter.md', files['chapter.md'], false);
  edit('guide.md', '[read](chapter.md#section)');
  h.command('markdown.showPreview');
  (await page(h)).send('openLink', { href: 'chapter.md#section' });
  const request = await h.next('open');
  assert.equal(request.path, target.path);
  h.send({ ...target, active: true });
  h.result(request);
  const selection = await h.next('selection');
  assert.equal(selection.path, target.path);
  assert.equal(selection.anchor.line, 2);
  await h.stop();
});

test('links of a preview can open editors to the side', async t => {
  const { h, edit } = await fixture(t, { files: { 'a.txt': 'text' }, settings: {
    'markdown.links.openLocation': 'beside', 'markdown.preview.openMarkdownLinks': 'inEditor',
  } });
  edit('guide.md', '[text](a.txt)');
  h.command('markdown.showPreview');
  (await page(h)).send('openLink', { href: 'a.txt' });
  const request = await h.next('open');
  assert.equal(basename(request.path), 'a.txt');
  assert.equal(request.column, -2);
  h.result(request, undefined, false);
  await h.stop(/Error: Cannot open .*a\.txt[^]*/);
});

test('a restored preview shows current unsaved content, and a double click opens the source line', async t => {
  const { h, edit } = await fixture(t);
  const doc = edit('restore.md', '# Draft\n\nLive\n\nText');
  writeFileSync(doc.path, '# Saved');
  const state = { resource: fileUri(doc.path), line: 2, resourceColumn: 1, locked: true };
  const draft = { id: 'old', title: 'Preview restore.md', viewType, owner, column: 1, active: false, find: true, state: JSON.stringify(state) };
  h.send({ type: 'restoreWebviews', panels: [draft] });
  const restored = await page(h);
  assert.equal(restored.first.restoredFrom, draft.id);
  assert.equal(restored.first.column, 1);
  assert.equal(restored.first.background, true);
  assert.equal(restored.find, true);
  assert.equal(restored.state.locked, true);
  assert.equal(restored.settings.line, 2);
  assert.match(restored.body, />Draft<\/h1>/);
  assert.equal((await h.next('webviewRestored')).id, restored.id);
  h.send({ type: 'blur' });
  h.send({ type: 'panelFocus', id: restored.id, editors: [null, restored.id] });
  restored.send('didClick', { line: 4 });
  // Show Source opens the editor, and then its line is revealed.
  for (let i = 0; i < 2; i++) {
    const request = await h.next('open');
    assert.equal(request.path, doc.path);
    h.send(doc);
    h.result(request);
  }
  assert.deepEqual((await h.next('selection')).anchor, pos(4));
  await h.stop();
});

test('an editor can turn into its preview and back', async t => {
  const { h, edit } = await fixture(t, { files: { 'static.md': '# Static' } });
  const doc = edit('static.md', '# Static');
  h.command('markdown.reopenAsPreview');
  const preview = await page(h);
  assert.equal(preview.viewType, staticType);
  assert.equal(preview.first.custom.path, doc.path);
  h.send({ ...doc, active: false });
  h.send({ type: 'blur' });
  h.send({ type: 'panelFocus', id: preview.id, editors: [preview.id] });
  let menus;
  do { menus = await h.next('menus'); } while (!menus.palette['markdown.reopenAsSource']);
  assert.equal(menus.panel, preview.id);
  assert.equal(menus.path, undefined);
  assert.equal(menus.palette['markdown.reopenAsPreview'], 0);
  assert.equal(menus.title[0].id, 'markdown.reopenAsSource');
  assert.ok(menus.bindings.some(b => b.id === 'markdown.togglePreview' && b.enabled));
  h.command('markdown.togglePreview');
  h.result(await h.next('customPlace'), preview.id);
  const request = await h.next('open');
  assert.equal(request.path, doc.path);
  h.send(doc);
  h.result(request);
  h.showPage(preview.first);
  await h.stop();
});

test('the menu of a page copies and opens images and leads to the setting for front matter', async t => {
  const { h, edit } = await fixture(t, { files: { 'a b.png': '' } });
  edit('images.md', '---\ntitle: Guide\n---\n\n![local](<a b.png>) ![web](https://example.com/b.png)');
  h.command('markdown.showPreviewToSide');
  const preview = await page(h);
  assert.match(preview.body, /data-vscode-context='{&quot;webviewSection&quot;:&quot;frontMatter&quot;}'/);
  h.send({ type: 'panelFocus', id: preview.id, editors: [null, preview.id] });
  let id = 0;
  const open = async context => {
    h.send({ type: 'pageMenu', id: ++id, panel: preview.id, context });
    return (await h.next('pageMenu')).items.map(item => item.title);
  };
  const run = command => h.send({ type: 'pageCommand', id, command });
  const image = { id: 'image-1', preventDefaultContextMenuItems: true, resource: preview.settings.source };
  assert.deepEqual(await open({ ...image, webviewSection: 'image', imageSource: 'https://example.com/b.png' }), ['Copy Image']);
  run('_markdown.copyImage');
  assert.equal((await posted(h, 'copyImage')).id, 'image-1');
  assert.deepEqual(await open({ ...image, webviewSection: 'localImage', imageSource: 'a%20b.png' }), ['Copy Image', 'Open Image']);
  run('_markdown.openImage');
  const request = await h.next('open');
  assert.equal(basename(request.path), 'a b.png');
  // The window shows it as it can, but there is no document.
  assert.equal(request.any, true);
  h.result(request);
  assert.deepEqual(await open({ webviewSection: 'frontMatter' }), ['Cut', 'Copy', 'Paste', 'Configure Frontmatter Visibility']);
  run('_markdown.openFrontMatterSettings');
  assert.equal((await h.next('nativeCommand')).arg, '@id:markdown.preview.frontMatter');
  await h.stop();
});
