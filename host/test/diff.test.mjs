import assert from 'node:assert/strict';
import { readFileSync, truncateSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { pathToFileURL } from 'node:url';
import { launch, project } from './helpers.mjs';

const fixture = resolve('test/diff-fixture');
const command = (h, ...args) => h.send({ type: 'command', id: 'test.diff', args });
async function inspect(h) {
  h.command('test.inspectDiff');
  return h.message();
}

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
  writeFileSync(p.path, '\n'.repeat(100_000));
  command(h, path);
  assert.match((await h.next('error')).text, /100,000 lines/);
  truncateSync(p.path, 16 * 1024 * 1024 + 1);
  command(h, path);
  assert.match((await h.next('error')).text, /16 MiB/);
  command(h);
  h.result(await h.next('diff'), undefined, false);
  assert.match((await h.next('error')).text, /Could not open/);
  assert.deepEqual(await inspect(h), { diff: false, documents: [] });
  await h.stop(/Error: (Diff requires UTF-8|Diff sources are limited|Could not open the diff editor)/g);
});
