import assert from 'node:assert/strict';
import { readFileSync, truncateSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { pathToFileURL } from 'node:url';
import { fileUri, launch, project } from './helpers.mjs';

const fixture = resolve('test/diff-fixture');
const command = (h, ...args) => h.send({ type: 'command', id: 'test.diff', args });
async function inspect(h) {
  h.command('test.inspectDiff');
  return h.message();
}

async function views(h, ...args) {
  h.send({ type: 'command', id: 'test.diffViews', args });
  return h.message();
}

function layout(h, tabs, active = 0) {
  h.send({ type: 'tabs', active, tabs, groups: tabs.map((_, i) => ({ id: i + 1, active: i, indices: [i] })) });
}

const range = ([line, character, last, column]) => ({ start: { line, character }, end: { line: last, character: column } });
const target = tab => ({ tabId: tab.id, modified: tab.modified, version: tab.diffVersion });
const measurement = (tab, ...spans) => ({ type: 'visibleRanges', ...target(tab), ranges: spans.map(range) });
const reveal = (tab, span, kind) => ({ type: 'diffReveal', ...target(tab), ...range(span), kind });
const comparison = (path, id, diffVersion) => ({
  id, kind: 'diff', title: 'Review', original: 'saved:/test.js?' + id, modified: fileUri(path), diffVersion,
});
const snapshot = (h, tab, text, encoding) => h.send({ type: 'diffDocument', ...target(tab), text, encoding });
const local = (h, ...args) => h.send({ type: 'command', id: 'test.localDiff', args });
const readOnly = { cached: true, edited: false, saved: false, workspaceSaved: false, savedAs: false, applied: false };

function stack(h, tabs, active = tabs.length ? 0 : -1) {
  h.send({ type: 'tabs', tabs, active, groups: [{ id: 1, active, indices: tabs.map((_, i) => i) }] });
}

test('an unopened local comparison exposes the native snapshot and viewport without opening or writing the file', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const tab = comparison(p.path, 'only', 70);
  const text = 'ab😀\r\nnext';
  snapshot(h, tab, text, 'utf16le');
  layout(h, [tab]);
  local(h);
  assert.deepEqual(await h.message(), {
    uri: tab.modified, text, version: 70, dirty: false, readonly: true, documents: 1, column: 1, shared: [1],
  });
  local(h, 'metadata');
  assert.deepEqual(await h.message(), ['javascript', 'utf16le']);
  const top = [0, 0, 0, 4];
  const next = [1, 0, 1, 4];
  h.send(measurement(tab, top));
  h.send(measurement(tab, [0, 0, 0, 3])); // bisects the surrogate pair
  assert.deepEqual(await views(h, 1, next, 2), { active: 1, views: [[1, [top]]], events: [[1, [top]]] });
  assert.deepEqual(await h.next('diffReveal'), reveal(tab, next, 2));
  local(h, 'write');
  assert.deepEqual(await h.message(), readOnly);
  assert.equal((await inspect(h)).text, text);
  assert.equal(readFileSync(p.path, 'utf8'), 'source');
  assert.ok(!h.pendingTypes().some(type => ['open', 'edit', 'saveRequest', 'workspaceEdit'].includes(type)));
  stack(h, []);
  assert.deepEqual((await inspect(h)).documents, []);
  await h.stop();
});

test('comparison refresh keeps the host line map aligned across bare CR and mixed EOLs', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  for (const [index, [wire, expected]] of [
    ['a\rb', 'a\nb'],
    ['a\rX', 'a\nX'],
    ['a\rbb\r\ncc\n😀', 'a\r\nbb\r\ncc\r\n😀'],
    ['a\rbb\r\ncc\n😀z', 'a\r\nbb\r\ncc\r\n😀z'],
  ].entries()) {
    const tab = comparison(p.path, 'eol', index + 1);
    snapshot(h, tab, wire);
    layout(h, [tab]);
    assert.equal((await inspect(h)).text, expected);
  }
  await h.stop();
});

test('showTextDocument opens real local text, live edits win, and closing restores the latest comparison', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const tab = comparison(p.path, 'review', 80);
  const file = { id: 'file', title: 'test.js', path: p.path, kind: 'text' };
  snapshot(h, tab, 'cached');
  layout(h, [tab]);
  const span = [0, 0, 0, 4];
  h.send(measurement(tab, span));
  local(h, 'show');
  const open = await h.next('open');
  assert.equal(open.path, p.path);
  assert.equal(open.column, -2);
  assert.equal(open.preview, false);
  const live = { type: 'document', path: p.path, tabId: file.id, text: 'source', active: true,
    version: 1, dirty: false, languageId: 'javascript' };
  // A low native version is valid on first open even after a high diff generation.
  layout(h, [tab, file], 1);
  h.send(live);
  h.result(open, file.id);
  const shared = { uri: tab.modified, text: live.text, version: 1, dirty: false, readonly: false,
    documents: 1, column: 2, shared: [1, 2] };
  assert.deepEqual(await h.message(), { ...shared, reused: false });
  const diff = await views(h, 1, 'edit');
  assert.equal(diff.edited, false);
  assert.deepEqual(diff.views[0][1], [span]);
  h.send({ type: 'command', id: 'test.diffViews', args: [2, 'edit'] });
  const edit = await h.next('edit');
  assert.equal(edit.path, p.path);
  assert.equal(edit.tabId, file.id);
  assert.equal(edit.version, 1);
  assert.equal(edit.text, 'changedource');
  h.send({ ...live, text: edit.text, version: 2, dirty: true });
  h.result(edit);
  assert.equal((await h.message()).edited, true);
  const refreshed = { ...tab, diffVersion: 81 };
  snapshot(h, refreshed, 'new comparison');
  layout(h, [refreshed, file]);
  h.send(live); // stale ordinary model
  local(h);
  assert.deepEqual(await h.message(), { ...shared, text: edit.text, version: 2, dirty: true, column: 1 });
  h.send({ type: 'close', path: p.path });
  layout(h, [refreshed]);
  local(h);
  assert.deepEqual(await h.message(), { ...shared, text: 'new comparison', version: 81, readonly: true, column: 1, shared: [1] });
  assert.deepEqual((await views(h, 1, span, 1)).views[0][1], [span]);
  assert.deepEqual(await h.next('diffReveal'), reveal(refreshed, span, 1));
  local(h, 'write');
  assert.deepEqual(await h.message(), readOnly);
  await h.stop();
});

test('a newer native model promotes the comparison document in place before returning its editable view', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const tab = comparison(p.path, 'first', 1);
  const file = { id: 'file', title: 'test.js', path: p.path, kind: 'text' };
  snapshot(h, tab, 'old');
  layout(h, [tab]);
  assert.deepEqual((await views(h)).views, [[1, []]]);
  local(h, 'show');
  const open = await h.next('open');
  h.send({ type: 'document', path: p.path, tabId: file.id, text: 'source', active: true,
    version: 2, dirty: false, languageId: 'javascript' });
  layout(h, [tab, file], 1);
  h.result(open, file.id);
  assert.deepEqual(await h.message(), {
    uri: tab.modified, text: 'source', version: 2, dirty: false, readonly: false,
    documents: 1, column: 2, shared: [1, 2], reused: true,
  });
  assert.deepEqual((await views(h)).views, [[1, []], [2, []]]);
  await h.stop();
});

test('a comparison opened after a dirty file keeps its own viewport while the live model remains authoritative', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const tab = comparison(p.path, 'later', 60);
  const file = { id: 'file', title: 'test.js', path: p.path, kind: 'text' };
  layout(h, [file]);
  h.send({ type: 'document', path: p.path, tabId: file.id, text: 'draft', active: true,
    version: 7, dirty: true, languageId: 'javascript' });
  snapshot(h, tab, 'saved\nother line');
  layout(h, [file, tab], 1);
  const state = { uri: tab.modified, text: 'draft', version: 7, dirty: true, readonly: false,
    documents: 1, column: 2, shared: [1, 2] };
  local(h);
  assert.deepEqual(await h.message(), state);
  // This row only exists in the immutable text painted by the comparison.
  const span = [1, 0, 1, 10];
  h.send(measurement(tab, span));
  const diff = await views(h, 2, 'edit');
  assert.equal(diff.edited, false);
  assert.deepEqual(diff.views.map(([, ranges]) => ranges), [[], [span]]);
  layout(h, [file]);
  local(h);
  assert.deepEqual(await h.message(), { ...state, column: 1, shared: [1] });
  await h.stop();
});

test('local comparisons share the newest retained snapshot across reorder, hiding, refresh, close and reopen', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const a = comparison(p.path, 'a', 20);
  const b = comparison(p.path, 'b', 21);
  snapshot(h, a, 'first', 'unknown');
  layout(h, [a]);
  snapshot(h, b, 'second');
  layout(h, [a, b]);
  const shared = { uri: b.modified, text: 'second', version: 21, dirty: false, readonly: true,
    documents: 1, column: 1, shared: [1, 2] };
  local(h);
  assert.deepEqual(await h.message(), shared);
  layout(h, [b, a]);
  local(h);
  assert.deepEqual(await h.message(), shared);
  stack(h, [a, b]); // newest comparison retained but not visible
  local(h);
  assert.deepEqual(await h.message(), { ...shared, shared: [1] });
  const details = { id: 'details', kind: 'extension', title: 'Details' };
  stack(h, [a, b, details], 2);
  assert.deepEqual(await inspect(h), { diff: false, documents: [a.modified] });
  layout(h, [a]);
  local(h);
  assert.deepEqual(await h.message(), { ...shared, text: 'first', version: 20, shared: [1] });
  local(h, 'metadata');
  assert.deepEqual(await h.message(), ['javascript', 'utf8']);

  const fresh = { ...a, diffVersion: 23 };
  snapshot(h, fresh, 'refreshed');
  layout(h, [fresh]);
  snapshot(h, fresh, 'duplicate payload');
  layout(h, [fresh]);
  snapshot(h, a, 'stale');
  layout(h, [fresh]);
  h.send(measurement(a, [0, 0, 0, 1]));
  assert.equal((await inspect(h)).text, 'refreshed');
  assert.deepEqual((await views(h)).views[0][1], []);
  stack(h, []);
  assert.deepEqual((await inspect(h)).documents, []);
  const reopened = { ...a, diffVersion: 24 };
  snapshot(h, reopened, 'reopened');
  layout(h, [reopened]);
  local(h);
  assert.deepEqual(await h.message(), { ...shared, text: 'reopened', version: 24, shared: [1] });
  await h.stop();
});

test('only matching tab IDs, modified URIs and generations can supply comparison documents', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const tab = comparison(resolve(p.root, 'review #2.js'), 'review', 5);
  for (const mismatch of [
    { id: 'other' }, { modified: fileUri(resolve(p.root, 'other.js')) }, { diffVersion: 4 },
  ]) {
    snapshot(h, { ...tab, ...mismatch }, 'wrong');
    layout(h, [tab]);
    assert.deepEqual((await inspect(h)).documents, []);
  }
  for (const modified of [tab.modified + '?rev=1', tab.modified + '#line', 'file://remote/test.js']) {
    const unsupported = { ...tab, modified };
    snapshot(h, unsupported, 'unsupported');
    layout(h, [unsupported]);
    assert.deepEqual((await inspect(h)).documents, []);
  }
  snapshot(h, tab, 'valid');
  layout(h, [tab]);
  for (const suffix of ['?rev=1', '#line']) {
    const alias = { ...tab, id: 'alias', modified: tab.modified + suffix, diffVersion: 6 };
    snapshot(h, alias, 'wrong');
    layout(h, [tab, alias]);
    assert.equal((await inspect(h)).text, 'valid');
    assert.equal((await views(h)).views.length, 1);
  }
  await h.stop();
});

test('comparisons sharing a modified URI retain independent views, reveals and refresh generations', async t => {
  const h = await launch(t, project(t), fixture);
  const tabs = [];
  for (const id of ['a', 'b']) {
    command(h, '_test_left:/sample.js?' + id);
    const request = await h.next('diff');
    const { title, original, modified } = request;
    tabs.push({ id, kind: 'diff', title, original, modified, diffVersion: 20 + tabs.length });
    layout(h, tabs);
    h.result(request);
  }
  const [a, b] = tabs;
  assert.equal(a.modified, b.modified);
  assert.notEqual(a.original, b.original);
  assert.deepEqual(await views(h), { active: 1, views: [[1, []], [2, []]], events: [] });
  const top = [0, 0, 0, 8];
  const next = [1, 2, 1, 7];
  const end = [2, 0, 2, 0];
  h.send(measurement(a, top, end));
  h.send(measurement(b, next));
  h.send(measurement(b, next));
  const pair = [[1, [top, end]], [2, [next]]];
  assert.deepEqual(await views(h, 2, top, 1), { active: 1, views: pair, events: pair });
  assert.deepEqual(await h.next('diffReveal'), reveal(b, top, 1));
  layout(h, [b, a]);
  const swapped = [pair[1], pair[0]];
  assert.deepEqual(await views(h, 1, end, 3), { active: 1, views: swapped, events: [] });
  assert.deepEqual(await h.next('diffReveal'), reveal(b, end, 3));
  assert.equal((await views(h, 2, 'edit')).edited, false);

  const refreshed = { ...a, diffVersion: 23 };
  layout(h, [b, refreshed]);
  h.send(measurement(a, next));
  h.send(measurement(refreshed, top, end));
  for (const invalid of [
    { modified: a.original }, { tabId: b.id }, { uri: a.modified }, { model: 1 },
    { path: '/other' }, { version: 1 }, { version: 24 }, { ranges: [range([2, 0, 3, 0])] },
  ]) h.send({ ...measurement(refreshed, next), ...invalid });
  assert.deepEqual(await views(h, 2, next, 2), { active: 1, views: swapped, events: [] });
  assert.deepEqual(await h.next('diffReveal'), reveal(refreshed, next, 2));
  h.send(measurement(refreshed, next));
  assert.deepEqual((await views(h)).events, [[1, [next]]]);
  layout(h, [b]);
  h.send(measurement(refreshed, top));
  assert.deepEqual(await views(h), { active: 1, views: [pair[1]], events: [] });
  await h.stop();
});

test('a local modified side routes reveals separately from its live file and cannot edit through the comparison', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const file = { id: 'file', title: 'test.js', path: p.path, kind: 'text' };
  const diff = { id: 'diff', title: 'Review', kind: 'diff', original: 'saved:/test.js', modified: fileUri(p.path), diffVersion: 81 };
  const span = [0, 0, 0, 4];
  layout(h, [file, diff]);
  h.send(measurement(diff, span));
  h.send({ type: 'document', path: p.path, tabId: file.id, text: 'ab😀\r\nnext', active: true, dirty: true,
    version: 7, languageId: 'javascript' });
  const pair = [[1, []], [2, [span]]];
  assert.deepEqual(await views(h, 2, 'edit'), { active: 1, views: pair, events: [], edited: false });
  h.send(measurement(diff, [0, 0, 0, 3])); // splits the surrogate pair
  h.send({ ...measurement(diff, [1, 0, 1, 4]), version: 7 }); // live document version
  assert.deepEqual(await views(h, 2, span, 0), { active: 1, views: pair, events: [] });
  assert.deepEqual(await h.next('diffReveal'), reveal(diff, span, 0));
  await views(h, 1, span, 3);
  assert.deepEqual(await h.next('revealRange'), { type: 'revealRange', path: file.path, tabId: file.id,
    kind: 3, ...range(span) });
  layout(h, [file, diff], 1);
  h.send(measurement(diff, [1, 0, 1, 4]));
  assert.deepEqual((await views(h)).events, [[2, [[1, 0, 1, 4]]]]);
  assert.equal((await inspect(h)).text, 'ab😀\r\nnext');
  await h.stop();
});

test('unversioned comparison tabs preserve the legacy full-document range and ignore viewport updates', async t => {
  const h = await launch(t, project(t), fixture);
  command(h);
  const request = await h.next('diff');
  const { title, original, modified } = request;
  const legacy = { id: 'old', kind: 'diff', title, original, modified };
  layout(h, [legacy]);
  h.result(request);
  const span = [1, 0, 1, 3];
  h.send({ ...measurement(legacy, span), version: 1 });
  assert.deepEqual(await views(h, 1, span, 1), { active: 1, views: [[1, [[0, 0, 2, 0]]]], events: [] });
  assert.ok(!h.pendingTypes().includes('diffReveal'));
  await h.stop();
});

test('side-by-side comparisons of the same resource each use their own source-control baseline', async t => {
  const h = await launch(t, project(t), fixture, resolve('test/scm-info-fixture'));
  h.send({ type: 'scm', op: 'open' });
  const tabs = [];
  for (const id of ['first', 'second']) {
    command(h, '_test_left:/sample.js?' + id);
    const request = await h.next('diff');
    const { title, original, modified } = request;
    tabs.push({ id, kind: 'diff', title, original, modified, diffVersion: 31 + tabs.length });
    layout(h, tabs, tabs.length - 1);
    h.result(request);
  }
  const results = new Map();
  while (results.size < 2) {
    const message = await h.message();
    if (message.kind === 'editor') results.set(message.column, message.entries[0]?.original);
  }
  assert.deepEqual(results, new Map([[1, 'first'], [2, 'second']]));
  await h.stop();
});

test('Provider-backed diff exposes virtual editors, title actions and a stable tab through focus and close', async t => {
  const h = await launch(t, project(t), fixture);
  assert.deepEqual((await h.next('menus')).title, []);
  command(h);
  const request = await h.next('diff');
  const { title, original, modified, before, after } = request;
  assert.equal(title, 'Review Changes');
  assert.equal(original, '_test_left:/sample.js');
  assert.equal(modified, '_test_right:/sample.js');
  assert.equal(before, 'line one\nold text\n');
  assert.equal(after, 'line one\nnew text\n');
  assert.equal(request.preserveFocus, false);
  assert.deepEqual((await h.next('menus')).title, []); // setContext outside a diff
  const tab = { id: 'review', kind: 'diff', title, original, modified };
  h.send({ type: 'tabs', active: 0, tabs: [tab] });
  h.send({ type: 'blur' });
  h.result(request);
  const expected = { uri: modified, text: after, diff: [original, modified], documents: [original, modified] };
  assert.deepEqual(await inspect(h), expected);
  const menu = await h.next('menus');
  assert.equal(menu.diffUri, modified);
  assert.deepEqual(menu.title.map(item => item.id), ['test.acceptDiff', 'test.rejectDiff']);
  // The side with the cursor has a bit of its own, and so does its selection.
  assert.deepEqual(menu.editor.map(item => item.visible), [0xa, 0xf0000]);
  for (const [index, verb] of ['Accepted', 'Rejected'].entries()) {
    const item = menu.title[index];
    assert.equal(item.icon.length, 1);
    h.send({ type: 'editorTitleCommand', command: item.id, groupId: 1, mask: 1, resourceUri: menu.diffUri });
    assert.equal((await h.next('message')).text, verb + ' ' + modified);
  }
  // Reopening the same pair refreshes the existing tab. The native client
  // resends its snapshot before acknowledging the command.
  command(h);
  const repeated = await h.next('diff');
  h.send({ type: 'tabs', active: 0, tabs: [tab] });
  h.result(repeated);
  assert.deepEqual(await inspect(h), expected);
  h.send({ type: 'tabs', active: 1, tabs: [tab, { id: 'page', kind: 'extension', title: 'Details' }] });
  assert.deepEqual(await inspect(h), { diff: false, documents: [original, modified] });
  assert.deepEqual((await h.next('menus')).title, []);
  h.send({ type: 'tabs', active: 0, tabs: [tab] });
  assert.deepEqual(await inspect(h), expected);
  h.send({ type: 'tabs', active: -1, tabs: [] });
  assert.deepEqual(await inspect(h), { diff: false, documents: [] });
  await h.stop();
});

test('Local diff reads unsaved text and a BOM-prefixed file without opening or writing either side', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const other = resolve(p.root, 'other #2.txt');
  writeFileSync(other, '\uFEFFdisk\r\n');
  h.send({ type: 'document', path: p.path, text: 'Unsaved 🍎', languageId: 'plaintext', version: 1, dirty: true, active: true });
  command(h, pathToFileURL(p.path).href, pathToFileURL(other).href, true);
  const request = await h.next('diff');
  assert.equal(request.before, 'Unsaved 🍎');
  assert.equal(request.after, 'disk\r\n');
  assert.equal(request.modifiedEncoding, 'utf8bom');
  assert.equal(request.preserveFocus, true);
  h.result(request);
  assert.equal((await inspect(h)).text, 'Unsaved 🍎');
  assert.equal(readFileSync(p.path, 'utf8'), 'source');
  assert.equal(readFileSync(other, 'utf8'), '\uFEFFdisk\r\n');
  await h.stop();
});

test('Invalid UTF-8, NULs, oversized inputs and rejected diff requests leave no virtual documents', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  command(h, null, '_test_right:/binary');
  assert.match((await h.next('error')).text, /UTF-8/);
  const path = pathToFileURL(p.path).href;
  writeFileSync(p.path, 'a\0b');
  command(h, path);
  assert.match((await h.next('error')).text, /UTF-8/);
  writeFileSync(p.path, '\n'.repeat(1_000_000));
  command(h, path);
  assert.match((await h.next('error')).text, /1,000,000 lines/);
  truncateSync(p.path, 50 * 1024 * 1024 + 1);
  command(h, path);
  assert.match((await h.next('error')).text, /50 MiB/);
  command(h);
  h.result(await h.next('diff'), undefined, false);
  assert.match((await h.next('error')).text, /Could not open/);
  assert.deepEqual(await inspect(h), { diff: false, documents: [] });
  await h.stop(/Error: (Diff requires UTF-8|Diff sources are limited|Could not open the diff editor)/g);
});
