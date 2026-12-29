import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';
import { gitWindow } from './git-window.mjs';


const extension = resolve('test/sheets-fixture');

function layout(h, ...tabs) {
  h.send({ type: 'tabs', active: tabs.length - 1, tabs, groups: [{ id: 1, active: tabs.length - 1, indices: tabs.map((_, i) => i) }] });
}

const local = path => ({ $mid: 1, scheme: 'file', path: path.replaceAll('\\', '/').replace(/^(?!\/)/, '/') });
const past = path => ({ $mid: 1, scheme: 'past', path });

async function setup(t, file, contents, settings) {
  const p = project(t);
  const path = join(p.root, file);
  writeFileSync(path, contents);
  if (settings) {
    mkdirSync(join(p.dir, 'state'));
    writeFileSync(join(p.dir, 'state', 'settings.json'), JSON.stringify(settings));
  }
  const h = await launch(t, p, extension);
  return { h, path, original: 'past:/' + file, modified: fileUri(path) };
}

/** What the window does for a comparison: a tab, and a page for each side. */
async function compare(h, event) {
  layout(h, { id: 'pair', kind: 'images', title: 'Pair', original: event.original ?? '', modified: event.modified ?? '' });
  h.send({ type: 'compareCustom', id: 'pair', ...event });
  const panels = [];
  for (const address of [event.original, event.modified]) if (address) panels.push(await h.next('panel'));
  panels.sort((a, b) => a.custom.compared.side - b.custom.compared.side);
  h.send({ type: 'panelFocus', id: panels.at(-1).id, editors: panels.map(panel => panel.id), columns: Object.fromEntries(panels.map(panel => [panel.id, 0])) });
  return panels;
}

async function shows(h, { id }) {
  h.send({ type: 'webviewMessage', id, message: 'ready' });
  const { id: from, message } = await h.next('postMessage');
  assert.equal(from, id);
  return message.title;
}

async function state(h) {
  h.command('sheets.state');
  return h.message();
}

/** Whether a page has something to save. */
async function dirty(h, id) {
  for (;;) {
    const state = await h.next('customState');
    if (state.id === id) return state.dirty;
  }
}

test('vscode.diff asks for the editor of an extension that wants to compare', async t => {
  const { h, path, original, modified } = await setup(t, 'a.sheet', 'new');
  const types = (await h.next('editorTypes')).types.filter(type => type.from === 'Sheets');
  assert.deepEqual(types.map(type => type.compares), [3, 0, 3, 3]);
  h.send({ type: 'command', id: 'vscode.diff', args: [past('/a.sheet'), local(path)] });
  const diff = await h.next('customDiff');
  assert.deepEqual([diff.viewType, diff.original, diff.modified, diff.title], ['sheets.text', original, modified, 'a.sheet ↔ a.sheet']);
  h.result(diff, 'pair');
  await h.stop();
});

test('both sides have a page, and the texts go with the comparison', async t => {
  const { h, path, original, modified } = await setup(t, 'a.sheet', 'new');
  const [old, next] = await compare(h, { viewType: 'sheets.text', original, modified });
  assert.deepEqual(old.custom, { path: original, binary: false, dirty: false, single: false, auto: false, compared: { tab: 'pair', side: 0 } });
  assert.deepEqual([next.custom.path, next.custom.compared.side, next.title], [path, 1, 'a.sheet']);
  assert.deepEqual([await shows(h, old), await shows(h, next)], ['past old', 'file new']);
  const seen = await state(h);
  assert.deepEqual(seen.pages.sort(), [[modified, true, true, 1], [original, true, false, 1]]);
  assert.deepEqual(seen.texts.sort(), [modified, original]);
  for (const { id } of [old, next]) h.send({ type: 'dispose', id });
  layout(h);
  const { pages, texts } = await state(h);
  assert.deepEqual(pages, []);
  assert.ok(!texts.includes(original));
  await h.stop();
});

test('contents that are no text open in an editor that only an extension has', async t => {
  const { h, path, original, modified } = await setup(t, 'a.grid', Uint8Array.of(0, 4));
  h.send({ type: 'command', id: 'vscode.diff', args: [past('/a.grid'), local(path)] });
  const diff = await h.next('customDiff');
  assert.equal(diff.viewType, 'sheets.grid');
  h.result(diff, 'pair');
  const [old, next] = await compare(h, { viewType: 'sheets.grid', original, modified });
  assert.deepEqual([await shows(h, old), await shows(h, next)], ['past 0,1,2', 'file 0,4']);
  // The old side takes changes, but nobody has to save them.
  h.send({ type: 'command', id: 'sheets.add', args: ['old'] });
  assert.equal((await h.next('postMessage')).message.title, 'past 0,1,2,4');
  assert.equal(await dirty(h, old.id), false);
  h.send({ type: 'command', id: 'sheets.add', args: ['new'] });
  assert.equal((await h.next('postMessage')).message.title, 'file 0,4,3');
  assert.equal(await dirty(h, next.id), true);
  h.send({ type: 'customAction', id: next.id, action: 'save' });
  assert.equal(await dirty(h, next.id), false);
  assert.deepEqual([...readFileSync(path)], [0, 4, 3]);
  // The same file in a tab of its own gets another page of the same document.
  h.send({ type: 'openEditor', path, viewType: 'sheets.grid' });
  const tab = await h.next('panel');
  assert.equal(tab.custom.compared, undefined);
  assert.equal(await shows(h, tab), 'file 0,4,3');
  h.send({ type: 'dispose', id: old.id });
  h.send({ type: 'dispose', id: next.id });
  assert.equal((await state(h)).gone, 1);
  await h.stop();
});

test('a side that cannot be shown says why, and the other one stays', async t => {
  const { h, modified } = await setup(t, 'a.broken', 'new');
  h.send({ type: 'compareCustom', id: 'pair', viewType: 'sheets.broken', modified });
  const { id, side, error } = await h.next('comparedPage');
  assert.deepEqual([id, side, error], ['pair', 1, 'This sheet is broken']);
  h.send({ type: 'compareCustom', id: 'pair', viewType: 'sheets.none', original: 'past:/a', modified });
  for (const _ of [0, 1]) assert.equal((await h.next('comparedPage')).error, 'No custom editor registered for sheets.none');
  await h.stop();
});

test('an extension can show both versions in one page or in two', async t => {
  const { h, path, modified } = await setup(t, 'a.both', 'new', { 'diffEditor.renderSideBySide': false });
  const before = join(path, '..', 'b.both');
  writeFileSync(before, 'old');
  const event = { type: 'compareCustom', id: 'pair', viewType: 'sheets.both', original: fileUri(before), modified };
  layout(h, { id: 'pair', kind: 'images', title: 'Pair', original: event.original, modified });
  h.send(event);
  const whole = await h.next('panel');
  assert.deepEqual([whole.custom.path, whole.custom.compared], [path, { tab: 'pair', side: 1, whole: true }]);
  assert.equal(await shows(h, whole), 'old → new');
  assert.deepEqual((await state(h)).texts.sort(), [modified, event.original]);
  // The setting asks for two pages, and the window closes the one that is there.
  h.command('sheets.columns');
  assert.equal((await h.next('compareAgain')).id, 'pair');
  h.send({ type: 'dispose', id: whole.id });
  h.send(event);
  const pages = [await h.next('panel'), await h.next('panel')];
  assert.deepEqual(pages.map(({ custom }) => custom.compared), [{ tab: 'pair', side: 0 }, { tab: 'pair', side: 1 }]);
  assert.deepEqual([await shows(h, pages[0]), await shows(h, pages[1])], ['original old', 'modified new']);
  await h.stop();
});

test('settings choose the editor of comparisons', async t => {
  const { h, path } = await setup(t, 'a.sheet', 'new', {
    'workbench.diffEditorAssociations': { '*.big.sheet': 'default', '*': 'sheets.none', '*.one': 'sheets.grid' },
    'workbench.editorAssociations': { '*.two': 'sheets.text', '*.three': 'sheets.grid' },
  });
  for (const [original, file, wanted] of [
    ['b.sheet', 'a.sheet', 'sheets.text'],
    ['a.big.sheet', 'a.big.sheet', undefined],
    // This one is only for comparisons that ask for it.
    ['a.one', 'a.one', 'sheets.grid'],
    ['a.two', 'a.two', 'sheets.text'],
    ['a.three', 'a.three', undefined],
    // Both sides need the same editor.
    ['a.txt', 'a.sheet', undefined],
  ]) {
    const side = join(path, '..', file);
    writeFileSync(side, 'new');
    h.send({ type: 'command', id: 'vscode.diff', args: [past('/' + original), local(side)] });
    const diff = await h.next(wanted ? 'customDiff' : 'diff');
    assert.equal(diff.viewType, wanted, file);
    if (!wanted) assert.deepEqual([diff.before, diff.after], ['old', 'new']);
    h.result(diff, 'pair');
  }
  await h.stop();
});

test('the old side of a change in Git has the address of the Git extension', async t => {
  const w = await gitWindow(t, { files: [extension] });
  const path = join(w.root, 'a.sheet');
  w.write('a.sheet', 'first');
  w.git('add', '.');
  await w.commit();
  w.write('a.sheet', 'second');
  const head = fileUri(path).replace('file:', 'code-gpui-head:');
  const [old, next] = await compare(w.h, { viewType: 'sheets.text', original: head, modified: fileUri(path) });
  assert.deepEqual([await shows(w.h, old), await shows(w.h, next)], ['git first', 'file second']);
  assert.equal(new URL(old.custom.path).protocol, 'git:');
  assert.equal(JSON.parse(decodeURIComponent(new URL(old.custom.path).search.slice(1))).ref, 'HEAD');
  await w.h.stop();
});
