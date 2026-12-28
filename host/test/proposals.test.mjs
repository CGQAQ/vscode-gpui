// The right side of a comparison can be a file of an extension that people
// can edit. Then the window gets its text for an editor.
import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

const fixture = resolve('test/proposal-fixture');
const right = 'line one\nnew text\n';

/** The window with one comparison that has the editor inside, as `inside` says. */
function compare(h, { original, modified, editor }, more = {}) {
  const text = { id: 'text', kind: 'virtual', uri: modified, title: editor.title, writable: true };
  const tab = { id: 'review', kind: 'diff', title: 'Proposal', original, modified, diffVersion: 1, languageId: editor.languageId,
    path: modified, view: text.id, inside: [text], ...more };
  h.send({ type: 'tabs', active: 0, tabs: [tab], groups: [{ id: 1, indices: [0], active: 0 }] });
}

async function start(t) {
  const p = project(t), h = await launch(t, p, fixture);
  const run = (id, ...args) => h.send({ type: 'command', id: 'proposal.' + id, args });
  const report = async () => {
    run('report', p.path);
    for (;;) {
      const said = await h.message();
      if (said.visible) return said;
    }
  };
  run('show', p.path, right);
  const diff = await h.next('diff');
  return { p, h, run, report, diff };
}

test('an extension can edit, save and close the text inside of a comparison', async t => {
  const { p, h, run, report, diff } = await start(t);
  assert.equal(diff.original, fileUri(p.path));
  assert.equal(diff.after, right);
  const { editor, modified } = diff, { uri, model } = editor;
  assert.deepEqual([uri, editor.text, editor.version, editor.writable, editor.languageId], [modified, right, 1, true, 'javascript']);
  compare(h, diff);
  h.result(diff);
  let now = await report();
  assert.deepEqual([now.text, now.dirty, now.same, now.active, now.visible], [right, false, true, '_test_proposal', ['_test_proposal']]);

  // The user types.
  const typed = right + 'by hand\n';
  h.send({ type: 'virtualChanged', uri, model, version: 2, text: typed, dirty: true });
  compare(h, diff, { dirty: true });
  now = await report();
  assert.deepEqual([now.text, now.dirty, now.version, now.tab], [typed, true, 2, [true, true]]);
  // They go to the original, and the text stays.
  h.send({ type: 'document', path: p.path, text: 'old\n', version: 1, languageId: 'javascript', active: true });
  compare(h, diff, { dirty: true, path: p.path, view: 'file', typesOriginal: true });
  now = await report();
  assert.deepEqual([now.text, now.dirty, now.active], [typed, true, 'file']);
  compare(h, diff, { dirty: true });

  // Its own edits go to the editor, too.
  run('edit', p.path, 0, 'so: ');
  const change = await h.next('workspaceEdit');
  const [edit] = change.virtualChanges;
  assert.deepEqual([edit.uri, edit.model, edit.version, edit.text], [uri, model, 2, 'so: ' + typed]);
  h.send({ type: 'virtualChanged', uri, model, version: 3, text: edit.text, dirty: true });
  h.result(change);
  assert.deepEqual(await h.message(), { applied: true, text: 'so: line one' });

  // Accepting saves what is in the editor.
  run('accept', { $mid: 1, scheme: '_test_proposal', path: decodeURIComponent(modified.slice(modified.indexOf(':') + 1)) });
  const save = await h.next('virtualSaveRequest');
  assert.deepEqual([save.uri, save.version], [uri, 3]);
  h.send({ type: 'virtualWrite', uri, model, version: 3, session: 1, reason: 'manual' });
  assert.equal((await h.next('virtualWritten')).error, undefined);
  h.result(save);
  compare(h, diff);
  const close = await h.next('closeTabs');
  h.send({ type: 'tabs', active: -1, tabs: [], groups: [{ id: 1, indices: [], active: -1 }] });
  h.result(close);
  assert.deepEqual(await h.message(), { accepted: 'so: ' + typed, edited: true, saved: true });
  now = await report();
  assert.deepEqual([now.text, now.visible], [undefined, []]);
  assert.deepEqual(now.log.slice(-3), ['write test.js', 'save', 'close']);
  await h.stop();
});

test('conditions of menus know that people can type in such a comparison', async t => {
  const { h, diff } = await start(t);
  compare(h, diff);
  h.result(diff);
  let menus;
  do menus = await h.next('menus'); while (menus.title.length < 2);
  assert.deepEqual(menus.title.map(({ title }) => title), ['Accept Proposal', 'Reject Proposal']);
  // The window takes one address only.
  assert.equal(menus.diffUri, diff.modified);
  assert.equal('virtualUri' in menus, false);
  await h.stop();
});

test('files that nobody can change, and texts without a file, have no editor in a comparison', async t => {
  const h = await launch(t, project(t), resolve('test/diff-fixture'));
  for (const sides of [[], ['_test_right:/sample.js', '_test_left:/sample.js']]) {
    h.send({ type: 'command', id: 'test.diff', args: sides });
    const diff = await h.next('diff');
    assert.equal(diff.editor, undefined);
    h.result(diff);
  }
  await h.stop();
});
