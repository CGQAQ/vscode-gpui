import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

const pos = (line, character) => ({ line, character });
const png = 'iVBORw==';

async function setup(t, files = {}, settings = {}) {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_MARKDOWN: '1' };
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  for (const [name, text] of Object.entries(files)) {
    const path = join(p.root, name);
    mkdirSync(join(path, '..'), { recursive: true });
    writeFileSync(path, text);
  }
  const h = await launch(t, p);
  let version = 0;
  const at = name => join(p.root, name);
  function edit(name, text, anchor = pos(0, 0), activePosition = anchor) {
    const doc = { type: 'document', path: at(name), version: ++version, languageId: 'markdown', text, dirty: true, active: true, anchor, activePosition };
    if (!existsSync(doc.path)) {
      mkdirSync(join(doc.path, '..'), { recursive: true });
      writeFileSync(doc.path, '');
    }
    h.send(doc);
    return doc;
  }
  async function supports(name) {
    for (;;) {
      const support = await h.next('pasteSupport');
      if (support.path === at(name) && support.builtin?.files && support.builtin.plain && support.builtin.canCopy) return support;
    }
  }
  const paste = (doc, content) => h.send({ ...doc, type: 'automaticPaste', text: undefined, builtin: true, preferences: [], ...content });
  const written = () => JSON.parse(readFileSync(at('.vscode/settings.json'), 'utf8'));
  async function action(doc, label, command) {
    h.send({ type: 'language', feature: 'codeAction', path: doc.path, version: doc.version, position: doc.activePosition, anchor: doc.anchor, command });
    const pick = await h.next('codeActionList');
    const index = pick.items.findIndex(item => item.label === label);
    assert.ok(index >= 0, label + ' is not in ' + pick.items.map(item => item.label).join(', '));
    h.result(pick, { index });
  }
  return { h, at, edit, supports, paste, written, action, dir: p.dir };
}

test('an address pasted over a word becomes a link, and without a selection it stays text', async t => {
  const { h, edit, supports, paste } = await setup(t);
  const url = 'https://example.com/a_b';
  const over = edit('a.md', 'Read this now', pos(0, 5), pos(0, 9));
  await supports('a.md');
  paste(over, { text: url });
  const change = await h.next('edit');
  assert.equal(change.text, 'Read [this](' + url + ') now');
  assert.deepEqual(change.tabstops.map(s => [s.start, s.end]).at(0), [6, 10]);
  h.result(change);
  paste(edit('a.md', 'Read ', pos(0, 5)), { text: url });
  assert.equal((await h.next('defaultPaste')).path, over.path);
  // In code and links, an address is only text.
  paste(edit('a.md', '`some code`', pos(0, 1), pos(0, 5)), { text: url });
  await h.next('defaultPaste');
  await h.stop();
});

test('the setting for addresses can always make links or never', async t => {
  const { h, edit, supports, paste } = await setup(t, {}, { 'markdown.editor.pasteUrlAsFormattedLink.enabled': 'always' });
  const doc = edit('a.md', '', pos(0, 0));
  await supports('a.md');
  paste(doc, { text: 'https://example.com' });
  const change = await h.next('edit');
  assert.equal(change.text, '[text](https://example.com)');
  h.result(change);
  await h.stop();
});

test('a pasted picture becomes a new file next to the document, with a free name', async t => {
  const { h, at, edit, supports, paste } = await setup(t, { 'docs/image.png': 'taken' });
  const doc = edit('docs/a.md', 'Look: ', pos(0, 6));
  await supports('docs/a.md');
  paste(doc, { image: { mime: 'image/png', name: 'image.png', base64: png } });
  const request = await h.next('resourceEdit');
  assert.deepEqual(request.operations, [{ operation: 'create', path: at('docs/image-1.png'), contents: png }]);
  const [change] = request.changes;
  assert.equal(change.path, doc.path);
  assert.equal(change.text, 'Look: ![alt text](image-1.png)');
  assert.deepEqual([change.tabstops[0].start, change.tabstops[0].end], [8, 16]);
  h.result(request);
  await h.stop();
});

test('pictures go to the folder in the settings, even if there is none yet', async t => {
  const { h, at, edit, supports, paste } = await setup(t, {}, {
    'markdown.copyFiles.destination': { '/docs/**/*': 'images/${documentBaseName}/' },
  });
  const doc = edit('docs/a.md', '', pos(0, 0));
  await supports('docs/a.md');
  paste(doc, { image: { mime: 'image/png', name: 'image.png', base64: png } });
  const request = await h.next('resourceEdit');
  assert.deepEqual(request.operations.map(o => o.path), [at(join('docs', 'images', 'a', 'image.png'))]);
  assert.equal(request.changes[0].text, '![alt text](images/a/image.png)');
  h.result(request);
  await h.stop();
});

test('copied files become links, pictures and players, and only foreign media is copied', async t => {
  const { h, at, edit, supports, paste, dir } = await setup(t, { 'notes/b c.md': '', 'clip.mp4': 'film' }, {
    'markdown.editor.filePaste.videoSnippet': '<video src="${src}" title="${title}"></video>',
  });
  const outside = join(dir, 'photo.png');
  writeFileSync(outside, Buffer.from(png, 'base64'));
  const doc = edit('a.md', '', pos(0, 0));
  await supports('a.md');
  paste(doc, { paths: [at('notes/b c.md')] });
  const link = await h.next('edit');
  assert.equal(link.text, '[text](<notes/b c.md>)');
  h.result(link);
  paste(doc, { paths: [at('clip.mp4')] });
  const film = await h.next('edit');
  assert.equal(film.text, '<video src="clip.mp4" title="Title"></video>');
  h.result(film);
  paste(doc, { paths: [outside] });
  const copied = await h.next('resourceEdit');
  assert.deepEqual(copied.operations, [{ operation: 'create', path: at('photo.png'), contents: png }]);
  assert.equal(copied.changes[0].text, '![alt text](photo.png)');
  h.result(copied);
  await h.stop();
});

test('a dropped picture becomes a Markdown image, and can be left where it is', async t => {
  const { h, at, edit, supports, dir } = await setup(t, {}, { 'markdown.editor.drop.copyIntoWorkspace': 'never' });
  const outside = join(dir, 'photo.png');
  writeFileSync(outside, Buffer.from(png, 'base64'));
  const doc = edit('a.md', 'x', pos(0, 0));
  await supports('a.md');
  h.send({ type: 'dropFiles', path: doc.path, version: doc.version, position: pos(0, 1), paths: [outside], chooses: true });
  const change = await h.next('edit');
  assert.equal(change.text, 'x![alt text](../photo.png)');
  assert.equal(change.path, at('a.md'));
  h.result(change);
  // The button below it offers the path.
  await h.next('transferChoices');
  h.send({ ...doc, version: 2, text: change.text });
  h.send({ type: 'changeTransfer', path: doc.path, version: 2 });
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(item => item.label),
    ['Insert Markdown Image', 'Insert Path', 'Configure preferred drop action...']);
  await h.stop();
});

test('any other dropped file becomes a link, but not in code', async t => {
  const { h, at, edit, supports } = await setup(t, { 'docs/plan b.txt': '' });
  const text = 'x\n```\ncode\n```\n';
  const doc = edit('a.md', text, pos(0, 0));
  await supports('a.md');
  const drop = { type: 'dropFiles', path: doc.path, version: doc.version, paths: [at('docs/plan b.txt')], chooses: true };
  h.send({ ...drop, position: pos(0, 1) });
  const link = await h.next('edit');
  assert.equal(link.text, 'x[text](<docs/plan b.txt>)' + text.slice(1));
  h.result(link);
  await h.next('transferChoices');
  h.send({ ...doc, version: 2 });
  h.send({ type: 'changeTransfer', path: doc.path, version: 2 });
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(item => item.label), ['Insert Markdown Link', 'Insert Relative Path', 'Insert Path', 'Configure preferred drop action...']);
  h.result(pick, null, false);
  h.send({ ...drop, version: 2, position: pos(2, 4) });
  const path = await h.next('edit');
  assert.equal(path.text, text.replace('code', 'codedocs/plan b.txt'));
  h.result(path);
  await h.stop();
});

test('a link of another program becomes a Markdown link, and an address goes in as it is', async t => {
  const { h, edit, supports } = await setup(t);
  const doc = edit('a.md', 'x ', pos(0, 0));
  await supports('a.md');
  const address = 'https://example.com/a page', drop = { type: 'dropFiles', path: doc.path, version: doc.version, position: pos(0, 2), chooses: true };
  h.send({ ...drop, texts: { 'text/plain': 'A page', 'text/html': '<a href="' + address + '">A page</a>', 'text/uri-list': address } });
  const link = await h.next('edit');
  assert.equal(link.text, 'x [text](https://example.com/a%20page)');
  h.result(link);
  await h.next('transferChoices');
  h.send({ ...doc, version: 2 });
  h.send({ type: 'changeTransfer', path: doc.path, version: 2 });
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(item => item.label), ['Insert Markdown Link', 'Insert Uri', 'Configure preferred drop action...']);
  h.result(pick, null, false);
  h.send({ ...drop, version: 2, texts: { 'text/plain': address, 'text/uri-list': address } });
  const plain = await h.next('edit');
  assert.equal(plain.text, 'x ' + address);
  h.result(plain);
  h.send({ ...doc, version: 3 });
  h.send({ ...drop, version: 3, texts: { 'text/plain': 'two\nlines ${1:x}' } });
  const lines = await h.next('edit');
  assert.equal(lines.text, 'x two\nlines ${1:x}');
  h.result(lines);
  await h.stop();
});

test('links in copied text still lead to their files after a paste elsewhere', async t => {
  const { h, edit, supports, paste } = await setup(t, { 'page.md': '# Page' });
  async function choose(copyId) {
    h.command('editor.action.pasteAs');
    const { requestId } = await h.next('clipboard');
    h.send({ type: 'result', requestId, ok: true, value: copied, copyId });
    const pick = await h.next('pick');
    h.result(pick, 1);
    return pick.items.map(item => item.label);
  }
  const text = '[Page](page.md) and [ref][x]\n\n[x]: https://example.com';
  const from = edit('a.md', text, pos(0, 0), pos(0, 28));
  await supports('a.md');
  const copied = text.slice(0, 28);
  h.send({ ...from, type: 'prepareCopy', text: copied, copyId: 'one', builtin: true });
  const to = edit('docs/b.md', '', pos(0, 0));
  await supports('docs/b.md');
  // The text goes in as it is, unless the user asks for more.
  paste(to, { text: copied, copyId: 'one' });
  await h.next('defaultPaste');
  assert.deepEqual(await choose('one'), ['Insert Plain Text', 'Paste and update pasted links',
    'Configure preferred paste action...']);
  const change = await h.next('edit');
  assert.equal(change.text, '[Page](../page.md) and [ref][x]\n\n[x]: https://example.com');
  h.result(change);
  await h.stop();
});

test('links follow a moved file after a question that can be answered for good', async t => {
  const { h, at, edit, supports, written } = await setup(t, {
    'old.md': '# Title\n[Back](a.md)', 'closed.md': 'See [it](old.md#title).\r\n', 'other.md': 'Nothing',
  }, { 'markdown.updateLinksOnFileMove.enabled': 'prompt' });
  edit('a.md', '[Old](./old.md)');
  await supports('a.md');
  mkdirSync(at('docs'));
  renameSync(at('old.md'), at('docs/new.md'));
  h.send({ type: 'fileOperation', operation: 'rename', path: at('old.md'), newPath: at('docs/new.md') });
  const question = await h.next('modalMessage');
  assert.equal(question.text, "Update Markdown links for 'new.md'?");
  assert.deepEqual(question.buttons.map(b => b.label), ['No', 'Yes', 'Always', 'Never']);
  h.result(question, question.buttons[2].handle);
  const { changes } = await h.next('workspaceEdit');
  assert.deepEqual(new Map(changes.map(c => [c.path, c.text])), new Map([
    [at('a.md'), '[Old](./docs/new.md)'],
    [at('closed.md'), 'See [it](docs/new.md#title).\r\n'],
    [at('docs/new.md'), '# Title\n[Back](../a.md)'],
  ]));
  assert.equal(written()['markdown.updateLinksOnFileMove.enabled'], 'always');
  await h.stop();
});

test('link definitions can be sorted, and a link can move to a definition that gets a name', async t => {
  const { h, edit, action } = await setup(t);
  const messy = edit('a.md', '[one][b] [two][a]\n\n[b]: b.md\n[unused]: c.md\n[a]: a.md', pos(0, 2));
  await action(messy, 'Organize link definitions', 'editor.action.sourceAction');
  const sorted = await h.next('edit');
  assert.equal(sorted.text, '[one][b] [two][a]\n\n[a]: a.md\n[b]: b.md');
  h.result(sorted);
  const doc = edit('b.md', '[one](https://example.com) and [two](https://example.com)', pos(0, 10));
  await action(doc, 'Extract to link definition', 'editor.action.refactor');
  const extracted = await h.next('edit');
  assert.equal(extracted.text, '[one][def] and [two][def]\n\n[def]: https://example.com');
  edit('b.md', extracted.text, pos(0, 0));
  h.result(extracted);
  assert.deepEqual((await h.next('selection')).anchor, pos(0, 6));
  assert.equal((await h.next('nativeCommand')).id, 'editor.action.rename');
  await h.stop();
});

test('a broken link can be left out of the check, which has a switch in the status bar', async t => {
  const { h, edit, action, written } = await setup(t, {}, { 'markdown.validate.enabled': true });
  const doc = edit('a.md', '[Gone](missing.md)\n\n[twice]: a.md\n[twice]: a.md\n[twice]', pos(0, 8));
  const { items } = await h.next('diagnostics');
  assert.deepEqual(items.map(item => item.line), [0, 2, 3]);
  await action(doc, "Exclude 'missing.md' from link validation.");
  const fixed = (await h.next('diagnostics')).items;
  assert.deepEqual(fixed.map(item => item.line), [2, 3]);
  assert.deepEqual(written()['markdown.validate.ignoredLinks'], ['missing.md']);
  let status;
  do status = await h.next('languageStatus'); while (!status.items.length);
  const [item] = status.items;
  assert.equal(item.parts[0].text, 'Markdown link validation enabled');
  assert.equal(item.source, 'Markdown Language Features');
  h.send({ type: 'languageStatusAction', revision: status.revision, id: item.id });
  assert.deepEqual((await h.next('diagnostics')).items, []);
  assert.equal(written()['markdown.validate.enabled'], false);
  await h.stop();
});

test('references to a file and headings of the workspace need no open document', async t => {
  const { h, at } = await setup(t, { 'page.md': '# Title', 'a.md': '[Page](page.md)\n\n[Same]: ./page.md#title', 'b/c.md': '## Second title' });
  h.send({ type: 'workspaceSymbols', session: 1, query: 'title' });
  const symbols = (await h.next('workspaceSymbols')).items;
  assert.deepEqual(symbols.map(s => s.name).sort(), ['# Title', '## Second title']);
  h.send({ type: 'command', id: 'markdown.findAllFileReferences', args: [{ $mid: 1, scheme: 'file', path: new URL(fileUri(at('page.md'))).pathname.replace('%3A', ':') }] });
  const shown = await h.next('showLocations');
  assert.equal(shown.path, at('page.md'));
  assert.deepEqual(shown.links.map(l => [l.targetUri, l.targetRange.start.line]), [[fileUri(at('a.md')), 0], [fileUri(at('a.md')), 2]]);
  h.result(shown);
  await h.stop();
});

test('links to folders show them, and mail addresses ask before they open', async t => {
  const { h, at, edit, supports } = await setup(t, { 'docs/x.md': '' });
  const doc = edit('a.md', '[Folder](docs) [Mail](mailto:me@example.com)');
  await supports('a.md');
  h.send({ type: 'documentLinks', path: doc.path, version: doc.version, session: 1 });
  assert.equal((await h.next('documentLinks')).items.length, 2);
  h.send({ type: 'runDocumentLink', path: doc.path, session: 1, index: 0 });
  const show = await h.next('nativeCommand');
  assert.equal(show.id, 'revealInExplorer');
  assert.equal(show.arg.fsPath, at('docs'));
  h.result(show);
  h.send({ type: 'runDocumentLink', path: doc.path, session: 1, index: 1 });
  const mail = await h.next('openExternal');
  assert.equal(mail.url, 'mailto:me@example.com');
  assert.equal(mail.clicked, true);
  h.result(mail, false, false);
  await h.stop();
});

test('links and pictures of the workspace can be chosen in a dialog', async t => {
  const { h, at, edit, supports } = await setup(t, { 'img/x y.png': png, 'b.md': '' });
  edit('docs/a.md', 'See ', pos(0, 4));
  await supports('docs/a.md');
  for (const [id, title, name, text] of [
    ['markdown.editor.insertLinkFromWorkspace', 'Insert link', 'b.md', 'See [](../b.md)'],
    ['markdown.editor.insertImageFromWorkspace', 'Insert image', 'img/x y.png', 'See ![alt text](<../img/x y.png>)'],
  ]) {
    h.command(id);
    const dialog = await h.next('fileDialog');
    assert.equal(dialog.title, title);
    assert.equal(dialog.defaultPath, at('docs'));
    assert.equal(JSON.stringify(dialog.filters ?? '').includes('png'), title === 'Insert image');
    h.result(dialog, [at(name)]);
    const change = await h.next('edit');
    assert.equal(change.text, text);
    h.result(change);
  }
  await h.stop();
});

test('links follow a folder without a question, and the setting can leave folders out', async t => {
  for (const enableForDirectories of [true, false]) {
    const { h, at, edit, supports } = await setup(t, { 'one/x.md': '[Up](../a.md)' }, {
      'markdown.updateLinksOnFileMove.enabled': 'always',
      'markdown.updateLinksOnFileMove.enableForDirectories': enableForDirectories,
    });
    edit('a.md', '[X](one/x.md) ![p](old.png)');
    await supports('a.md');
    renameSync(at('one'), at('two'));
    h.send({ type: 'fileOperation', operation: 'rename', path: at('one'), newPath: at('two'), folder: true });
    if (enableForDirectories) {
      const change = await h.next('edit');
      assert.equal(change.text, '[X](two/x.md) ![p](old.png)');
      h.result(change);
    } else {
      // The next move is a picture, and the only one with an answer.
      writeFileSync(at('new.png'), png);
      h.send({ type: 'fileOperation', operation: 'rename', path: at('old.png'), newPath: at('new.png') });
      const change = await h.next('edit');
      assert.equal(change.text, '[X](one/x.md) ![p](new.png)');
      h.result(change);
    }
    await h.stop();
  }
});

test('places that lead to the same target are marked only with the setting', async t => {
  for (const enabled of [false, true]) {
    const { h, edit, supports } = await setup(t, {}, { 'markdown.occurrencesHighlight.enabled': enabled });
    const doc = edit('a.md', '# Title\n\n[a](#title) [b](#title)', pos(0, 3));
    await supports('a.md');
    h.send({ type: 'documentHighlights', session: 1, path: doc.path, version: doc.version, position: doc.activePosition });
    const { items } = await h.next('documentHighlights');
    assert.equal(items.length, enabled ? 3 : 0);
    await h.stop();
  }
});

test('a new name for the address of a link moves the file and changes all links to it', async t => {
  const { h, at, edit, supports } = await setup(t, { 'old.md': '# Old', 'b.md': '[Same](old.md#old)' });
  const doc = edit('a.md', '[Old](old.md)', pos(0, 8));
  await supports('a.md');
  h.send({ type: 'language', feature: 'renameSymbol', path: doc.path, version: doc.version, position: doc.activePosition, anchor: doc.anchor });
  const name = await h.next('pick');
  assert.equal(name.initialValue, 'old.md');
  h.result(name, 'docs/new.md');
  const request = await h.next('resourceEdit');
  assert.deepEqual(request.operations, [{ operation: 'rename', path: at('old.md'), newPath: at('docs/new.md') }]);
  assert.deepEqual(request.changes.map(c => c.text), ['[Old](docs/new.md)', '[Same](docs/new.md#old)']);
  h.result(request);
  await h.stop();
});
