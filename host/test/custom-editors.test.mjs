import assert from 'node:assert/strict';
import { test } from 'node:test';
import { setTimeout as delay } from 'node:timers/promises';
import { existsSync, mkdirSync, readFileSync, renameSync, symlinkSync, unlinkSync, writeFileSync } from 'node:fs';
import { join, relative, resolve } from 'node:path';
import { fileUri, launch, project } from './helpers.mjs';

const extension = resolve('../examples/custom-editors');

async function setup(t, file) {
  const p = project(t);
  const path = join(p.root, file);
  const text = '- [ ] 🍎\r\n- [x] 🚀\r\n';
  writeFileSync(path, text);
  const h = await launch(t, p, extension);
  const doc = { type: 'document', path, languageId: 'plaintext', active: true, dirty: false, text, version: 1 };
  h.send(doc);
  return { path, h, doc };
}

async function panelFor(h, path, binary) {
  const panel = await h.next('panel');
  assert.equal(panel.custom.path, path);
  assert.equal(panel.custom.binary, binary);
  assert.equal(panel.roots.length, 1);
  assert.equal(relative(panel.roots[0], extension), '');
  assert.equal(panel.enableScripts, true);
  assert.match(panel.html, /editor\.js/);
  h.send({ type: 'panelFocus', id: panel.id });
  h.send({ type: 'blur' });
  const post = message => h.send({ type: 'webviewMessage', id: panel.id, message });
  post({ type: 'ready' });
  const data = (await h.next('postMessage')).message;
  return { id: panel.id, post, data, reopen: panel.custom.reopen, restored: panel.custom.restored };
}

test('automatic selector activates a custom text editor over the live document', async t => {
  const { h, path, doc } = await setup(t, 'sample.checklist');
  h.send({ type: 'openEditor', path, auto: true });
  const { id, data, post } = await panelFor(h, path, false);
  assert.equal(data.items[0].label, '🍎');
  post({ type: 'edit', index: 0, version: 1 });
  const edit = await h.next('edit');
  assert.equal(edit.text, doc.text.replace('[ ]', '[x]'));
  h.send({ ...doc, text: edit.text, active: false, dirty: true, version: 2 });
  h.result(edit);
  const change = (await h.next('postMessage')).message;
  assert.ok(change.dirty && change.items[0].checked);
  h.command('workbench.action.files.save');
  const save = await h.next('saveRequest');
  assert.equal(save.path, path);
  h.send({ type: 'save', path });
  h.result(save);
  assert.equal((await h.next('postMessage')).message.dirty, false);
  h.send({ type: 'dispose', id });
  h.send({ type: 'close', path });
  await h.stop();
});

test('the window knows the editors for files', async t => {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_NOTEBOOKS: '1' };
  const h = await launch(t, p, extension);
  const { types } = await h.next('editorTypes');
  const own = types.filter(type => type.from === 'Checklist and Hex Editors');
  assert.deepEqual(own.map(({ label, optional, include }) => [label, optional, include]), [
    ['Checklist', false, ['*.checklist']], ['Checklist', true, ['*.md']],
    ['Hex Editor', false, ['*.bytegrid']],
  ]);
  const book = types.find(type => type.id === 'jupyter-notebook');
  assert.deepEqual([book.notebook, book.include, book.from], [true, ['*.ipynb'], undefined]);
  await h.stop();
});

test('priority option contributes to Reopen Editor With and vscode.openWith', async t => {
  const { h, path, doc } = await setup(t, 'sample.md');
  h.send({ type: 'openEditor', path, auto: true });
  h.send({ type: 'openEditor', path, pick: true });
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(item => item.label), ['Checklist', 'Text Editor']);
  h.result(pick, 0);
  const first = await panelFor(h, path, false);
  h.send({ type: 'openEditor', path, pick: true });
  h.result(await h.next('pick'), 1);
  h.result(await h.next('customPlace'), first.id);
  const open = await h.next('open');
  assert.equal(open.path, path);
  h.send({ type: 'dispose', id: first.id });
  h.send(doc);
  h.result(open);
  h.command('sample.tasks.open');
  const second = await panelFor(h, path, false);
  assert.notEqual(second.id, first.id);
  h.send({ type: 'dispose', id: second.id });
  await h.stop();
});

test('a new text without a name has a page that follows it', async t => {
  const { h, doc } = await setup(t, 'other.checklist');
  const path = 'untitled:Untitled-1';
  h.send({ ...doc, path, dirty: true });
  h.send({ type: 'openEditor', path, viewType: 'sample.tasks' });
  const { data, post } = await panelFor(h, path, false);
  assert.equal(data.items[0].label, '🍎');
  post({ type: 'edit', index: 0, version: 1 });
  const edit = await h.next('edit');
  assert.equal(edit.path, path);
  h.send({ ...doc, path, text: edit.text, active: false, dirty: true, version: 2 });
  h.result(edit);
  assert.equal((await h.next('postMessage')).message.items[0].checked, true);
  // Nobody has this one, so the window cannot show it.
  h.send({ type: 'openEditor', path: 'untitled:Untitled-2', viewType: 'sample.tasks' });
  assert.match((await h.next('error')).text, /only show files/);
  await h.stop(/Error: This editor can only show files/);
});

test('several files are asked about one after another, and open after the last one', async t => {
  const { h, path, doc } = await setup(t, 'sample.md');
  const other = join(path, '..', 'other.md');
  writeFileSync(other, doc.text);
  h.send({ ...doc, path: other, active: false });
  const files = [{ path, options: { position: 0 } }, { path: other, options: { position: 0 } }];
  const ask = async (name, choice) => {
    const pick = await h.next('pick');
    assert.equal(pick.placeholder, 'Select editor for ' + name);
    h.result(pick, choice);
  };
  // Nothing opens if the user closes one of the lists.
  h.send({ type: 'reopenEditors', files });
  await ask('sample.md', 0);
  h.result(await h.next('pick'), null, false);
  h.send({ type: 'reopenEditors', files });
  await ask('sample.md', 0);
  await ask('other.md', 0);
  const last = await panelFor(h, other, false);
  const first = await panelFor(h, path, false);
  for (const { id } of [first, last]) h.send({ type: 'dispose', id });
  await h.stop();
});

test('toggling the type of an editor takes the next one for the file', async t => {
  const { h, path, doc } = await setup(t, 'sample.md');
  const toggle = { type: 'openEditor', path, toggle: true };
  h.send(toggle);
  const panel = await panelFor(h, path, false);
  h.send(toggle);
  h.result(await h.next('customPlace'), panel.id);
  const open = await h.next('open');
  assert.equal(open.path, path);
  h.send({ type: 'dispose', id: panel.id });
  h.send(doc);
  h.result(open);
  // A file with one kind of editor stays as it is.
  const plain = join(path, '..', 'plain.txt');
  writeFileSync(plain, 'text');
  h.send({ ...doc, path: plain });
  h.send({ ...toggle, path: plain });
  h.send({ type: 'openEditor', path, viewType: 'sample.tasks' });
  await panelFor(h, path, false);
  await h.stop();
});

test('binary CustomDocument provider owns undo, redo, saved state and disposal', async t => {
  const p = project(t);
  const path = join(p.root, 'sample.bytegrid');
  writeFileSync(path, Buffer.from([0, 255, 241]));
  const h = await launch(t, p, extension);
  const open = { type: 'openEditor', path, auto: true, readError: 'Binary' };
  h.send(open);
  const { id, data, post } = await panelFor(h, path, true);
  assert.deepEqual(data.bytes, [0, 255, 241]);
  const assertState = async (byte, dirty) => {
    assert.equal((await h.next('customState')).dirty, dirty);
    assert.equal((await h.next('postMessage')).message.bytes[0], byte);
  };
  post({ type: 'edit', index: 0, value: 42 });
  await assertState(42, true);
  const run = action => h.send({ type: 'customAction', id, action });
  run('undo');
  await assertState(0, false);
  run('redo');
  await assertState(42, true);
  run('save');
  assert.equal((await h.next('customState')).dirty, false);
  assert.deepEqual([...readFileSync(path)], [42, 255, 241]);
  run('undo');
  await assertState(0, true);
  post({ type: 'edit', index: 0, value: 11 });
  await assertState(11, true);
  h.send({ type: 'customAction', id, action: 'save', close: true });
  assert.equal((await h.next('customState')).close, true);
  h.send({ type: 'dispose', id });
  const reopen = { group: 1, index: 0, pinned: true, layout: null };
  h.send({ type: 'openEditor', path, viewType: 'sample.hex', reopen });
  const reopened = await panelFor(h, path, true);
  assert.deepEqual(reopened.reopen, reopen);
  assert.notEqual(reopened.id, id);
  assert.equal(reopened.data.bytes[0], 11);
  h.send({ type: 'dispose', id: reopened.id });
  await h.stop();
});

async function backup(t) {
  const p = project(t);
  const path = join(p.root, 'edited.bytegrid');
  writeFileSync(path, Buffer.from([0, 255]));
  const h = await launch(t, p, extension);
  h.send({ type: 'customRecovery', drafts: [] });
  h.send({ type: 'openEditor', path, auto: true, readError: 'Binary' });
  const panel = await panelFor(h, path, true);
  panel.post({ type: 'edit', index: 0, value: 73 });
  const state = await h.next('customState');
  assert.equal(state.dirty, true);
  const request = await h.next('customBackup');
  assert.equal(request.revision, state.revision);
  assert.equal(request.draft.extension, 'code-gpui.custom-editors');
  assert.equal(request.draft.path, path);
  assert.deepEqual([...readFileSync(new URL(request.draft.backupId))], [73, 255]);
  assert.deepEqual([...readFileSync(path)], [0, 255]);
  h.result(request);
  return { p, path, h, panel, draft: request.draft };
}

test('Save As keeps the source on disk and retires the old backup only after the new editor attaches', async t => {
  const { p, path, h, panel, draft } = await backup(t);
  const dest = join(p.root, 'copy.bytegrid');
  await h.next('postMessage');
  h.send({ type: 'customAction', id: panel.id, action: 'saveAs', destination: dest, revision: 1 });
  const saved = await panelFor(h, dest, true);
  assert.deepEqual(saved.data.bytes, [73, 255]);
  const request = await h.next('customSavedAs');
  assert.equal(request.targetId, saved.id);
  assert.equal(request.path, dest);
  assert.ok(existsSync(new URL(draft.backupId)));
  h.result(request);
  const state = await h.next('customState');
  assert.equal(state.close, true);
  assert.equal(state.dirty, false);
  assert.equal(state.savedAs, saved.id);
  h.send({ type: 'dispose', id: panel.id });
  await h.stop();
  assert.equal(existsSync(new URL(draft.backupId)), false);
  assert.deepEqual([...readFileSync(path)], [0, 255]);
  assert.deepEqual([...readFileSync(dest)], [73, 255]);
});

for (const edit of [true, false]) {
  test('Save As keeps the dirty source after ' + (edit ? 'a newer edit' : 'the destination is refused'), async t => {
    const { p, path, h, panel, draft } = await backup(t);
    await h.next('postMessage');
    const dest = join(p.root, 'copy.bytegrid');
    h.send({ type: 'customAction', id: panel.id, action: 'saveAs', destination: dest, revision: 1 });
    await panelFor(h, dest, true);
    const request = await h.next('customSavedAs');
    if (edit) {
      panel.post({ type: 'edit', index: 1, value: 12 });
      assert.equal((await h.next('customState')).dirty, true);
    }
    h.result(request, null, edit);
    assert.match((await h.next('message')).text, /original editor/);
    assert.ok(existsSync(new URL(draft.backupId)));
    const next = await h.next('customBackup');
    assert.equal(next.revision, edit ? 2 : 1);
    assert.deepEqual([...readFileSync(new URL(next.draft.backupId))], [73, edit ? 12 : 255]);
    h.result(next);
    await h.stop();
    assert.deepEqual([...readFileSync(path)], [0, 255]);
    assert.deepEqual([...readFileSync(dest)], [73, 255]);
  });
}

test('Save As refuses stale requests and a newly occupied destination', async t => {
  const { p, path, h, panel } = await backup(t);
  const destination = join(p.root, 'occupied.bytegrid');
  writeFileSync(destination, Buffer.from([8]));
  const send = revision => h.send({ type: 'customAction', id: panel.id, action: 'saveAs', destination, revision });
  send(0);
  assert.match((await h.next('error')).text, /Stale/);
  send(1);
  assert.match((await h.next('error')).text, /destination changed/);
  assert.deepEqual([...readFileSync(path)], [0, 255]);
  assert.deepEqual([...readFileSync(destination)], [8]);
  await h.stop(/Error: (Stale Save As request|Save As destination changed[^\n]*)/g);
});

test('restore dirty provider bytes after a host crash and save the restored model', async t => {
  const { p, path, h, draft } = await backup(t);
  await h.crash();
  const second = await launch(t, p, extension);
  second.send({ type: 'customRecovery', drafts: [draft] });
  const panel = await panelFor(second, path, true);
  assert.deepEqual(panel.data.bytes, [73, 255]);
  second.send({ type: 'customAction', id: panel.id, action: 'save' });
  assert.equal((await second.next('customState')).dirty, false);
  assert.deepEqual([...readFileSync(path)], [73, 255]);
  // The killed process leaves the Code - OSS lock for stale-lock recovery.
  await second.stop(/Error: EEXIST: [^\n]*vscode\.lock[^\n]*/g);
  assert.equal(existsSync(new URL(draft.backupId)), false);
});

test('tabs that wait get their page, and only the window hears of one without', async t => {
  const { p, path, h, draft } = await backup(t);
  await h.crash();
  const second = await launch(t, p, extension);
  // The unsaved bytes go to the tab that waits for them.
  second.send({ type: 'customRecovery', drafts: [{ ...draft, replaces: 'unopened:1' }] });
  const ask = more => second.send({ type: 'openEditor', path, replaces: 'unopened:2', quiet: true, ...more });
  const panel = await second.next('panel');
  assert.deepEqual([panel.custom.replaces, panel.custom.restored], ['unopened:1', true]);
  // This extension has only one page for a file. The first one stays in front.
  ask({ viewType: 'sample.hex', options: { position: 1, preserveFocus: true } });
  assert.equal((await second.next('noEditor')).error, 'This editor shows a file only once');
  ask({ viewType: 'test.gone' });
  assert.deepEqual(await second.next('noEditor'),
    { type: 'noEditor', path, replaces: 'unopened:2', error: 'No custom editor registered for test.gone' });
  const missing = join(p.root, 'missing.bytegrid');
  ask({ path: missing, viewType: 'sample.hex' });
  const answer = await second.next('noEditor');
  assert.equal(answer.path, missing);
  assert.match(answer.error, /ENOENT/);
  // Somebody else also gets a message.
  ask({ viewType: 'test.gone', quiet: false });
  await second.next('noEditor');
  assert.match((await second.next('error')).text, /No custom editor registered/);
  second.send({ type: 'customAction', id: panel.id, action: 'discard' });
  await second.stop(/Error: (EEXIST: [^\n]*vscode\.lock|No custom editor registered)[^\n]*/g);
});

test('unsaved bytes go along when their file gets another name, and when its folder does', async t => {
  const { p, path, h, panel, draft } = await backup(t);
  await h.next('postMessage');
  let { id } = panel, from = path;
  const folders = ['first', 'second'].map(name => join(p.root, name));
  mkdirSync(folders[0]);
  const file = folder => join(folder, 'renamed.bytegrid');
  for (const [old, next, now] of [[path, file(folders[0]), file(folders[0])], [...folders, file(folders[1])]]) {
    h.send({ type: 'dispose', id });
    renameSync(old, next);
    h.send({ type: 'customMoved', path: old, newPath: next });
    h.send({ type: 'openEditor', path: now, viewType: 'sample.hex', replaces: 'tab' });
    const moved = await panelFor(h, now, true);
    assert.deepEqual(moved.data.bytes, [73, 255]);
    assert.ok(moved.restored);
    assert.equal(existsSync(from), false);
    [id, from] = [moved.id, now];
  }
  h.send({ type: 'customAction', id, action: 'save' });
  assert.equal((await h.next('customState')).dirty, false);
  assert.deepEqual([...readFileSync(from)], [73, 255]);
  await h.stop();
  assert.equal(existsSync(new URL(draft.backupId)), false);
});

test('checkpoint rejection preserves the last committed draft and deletes only the rejected copy', async t => {
  const { h, panel, draft } = await backup(t);
  await h.next('postMessage');
  panel.post({ type: 'edit', index: 0, value: 91 });
  const state = await h.next('customState');
  const request = await h.next('customBackup');
  assert.equal(request.revision, state.revision);
  assert.notEqual(request.draft.backupId, draft.backupId);
  h.result(request, 'rejected', false);
  assert.match((await h.next('message')).text, /Cannot back up/);
  await h.stop();
  assert.deepEqual([...readFileSync(new URL(draft.backupId))], [73, 255]);
  assert.equal(existsSync(new URL(request.draft.backupId)), false);
});

test('edits during a delayed checkpoint coalesce into the latest revision after acknowledgement', async t => {
  const { h, panel, path } = await backup(t);
  async function change(value) {
    panel.post({ type: 'edit', index: 0, value });
    return h.next('customState');
  }
  await change(74);
  const pending = await h.next('customBackup');
  await change(75);
  await delay(400); // Exceed the debounce while the native reply is outstanding.
  const latest = await change(76);
  h.result(pending);
  const current = await h.next('customBackup');
  assert.equal(current.revision, latest.revision);
  assert.deepEqual([...readFileSync(new URL(current.draft.backupId))], [76, 255]);
  h.result(current);
  await h.stop();
  assert.equal(existsSync(new URL(pending.draft.backupId)), false);
  assert.deepEqual([...readFileSync(path)], [0, 255]);
});

test('a different provider cannot claim a backup and discard leaves changed disk bytes untouched', async t => {
  const { p, path, h, draft } = await backup(t);
  await h.stop();
  const mismatch = await launch(t, p, extension);
  mismatch.send({ type: 'customRecovery', drafts: [{ ...draft, extension: 'someone.else' }] });
  assert.match((await mismatch.next('message')).text, /Could not restore/);
  await mismatch.stop();
  writeFileSync(path, Buffer.from([32, 8, 16]));
  const second = await launch(t, p, extension);
  second.send({ type: 'customRecovery', drafts: [draft] });
  const panel = await panelFor(second, path, true);
  assert.deepEqual(panel.data.bytes, [73, 255]);
  assert.match((await second.next('message')).text, /Saving is blocked/);
  second.send({ type: 'customAction', id: panel.id, action: 'discard', close: true });
  assert.equal((await second.next('customState')).close, true);
  second.send({ type: 'dispose', id: panel.id });
  await second.stop();
  assert.deepEqual([...readFileSync(path)], [32, 8, 16]);
  assert.equal(existsSync(new URL(draft.backupId)), false);
});

test('a late result cannot resurrect a checkpoint after undo to saved state', async t => {
  const { path, h, draft, panel } = await backup(t);
  await h.next('postMessage');
  panel.post({ type: 'edit', index: 0, value: 42 });
  await h.next('customState');
  const next = await h.next('customBackup');
  h.send({ type: 'customAction', id: panel.id, action: 'undo' });
  h.result(next);
  assert.equal((await h.next('customState')).dirty, true);
  h.send({ type: 'customAction', id: panel.id, action: 'undo' });
  assert.equal((await h.next('customState')).dirty, false);
  await h.stop();
  assert.equal(existsSync(new URL(draft.backupId)), false);
  assert.equal(existsSync(new URL(next.draft.backupId)), false);
  assert.deepEqual([...readFileSync(path)], [0, 255]);
});

test('a missing local backup reopens clean from disk only after native cleanup acknowledges that exact draft', async t => {
  const { p, path, h, draft } = await backup(t);
  await h.stop();
  assert.equal(draft.local, true);
  // Simulate a completed provider save followed by a crash before the
  // workbench could remove the stale index entry.
  writeFileSync(path, Buffer.from([73, 255]));
  unlinkSync(new URL(draft.backupId));
  const second = await launch(t, p, extension);
  second.send({ type: 'customRecovery', drafts: [draft] });
  const stale = await second.next('missingCustomBackup');
  assert.deepEqual(stale.draft, draft);
  second.result(stale);
  assert.match((await second.next('message')).text, /missing.*version on disk/);
  const panel = await panelFor(second, path, true);
  assert.equal(panel.restored, false);
  assert.deepEqual(panel.data.bytes, [73, 255]);
  panel.post({ type: 'edit', index: 0, value: 99 });
  assert.equal((await second.next('customState')).dirty, true);
  const newer = await second.next('customBackup');
  assert.notEqual(newer.draft.backupId, draft.backupId);
  second.result(newer);
  await second.stop();
});

test('a rejected missing-file report retains the draft and retries on explicit open', async t => {
  const { p, path, h, draft } = await backup(t);
  await h.stop();
  unlinkSync(new URL(draft.backupId));
  const second = await launch(t, p, extension);
  second.send({ type: 'customRecovery', drafts: [draft] });
  second.result(await second.next('missingCustomBackup'), null, false);
  assert.match((await second.next('message')).text, /Could not restore/);
  writeFileSync(new URL(draft.backupId), Buffer.from([73, 255]));
  second.send({ type: 'openEditor', path, auto: true, readError: 'Binary' });
  const panel = await panelFor(second, path, true);
  assert.equal(panel.restored, true);
  assert.deepEqual(panel.data.bytes, [73, 255]);
  await second.stop();
});

test('local backup recovery refuses paths outside extension storage', async t => {
  const { p, path, h, draft } = await backup(t);
  await h.stop();
  const outside = join(p.root, '03f65680-5540-4f82-a10b-adcbaf007aa2');
  writeFileSync(outside, Buffer.from([42]));
  const second = await launch(t, p, extension);
  second.send({ type: 'customRecovery', drafts: [{ ...draft, backupId: fileUri(outside) }] });
  assert.match((await second.next('message')).text, /Could not restore/);
  assert.deepEqual([...readFileSync(outside)], [42]);
  assert.deepEqual([...readFileSync(path)], [0, 255]);
  await second.stop();
});

test('local backup recovery refuses a symlink replacing an owned destination', async t => {
  const { p, path, h, draft } = await backup(t);
  await h.stop();
  unlinkSync(new URL(draft.backupId));
  try { symlinkSync(path, new URL(draft.backupId)); }
  catch (e) {
    if (e.code === 'EPERM') return t.skip('Creating symlinks requires permission');
    throw e;
  }
  const second = await launch(t, p, extension);
  second.send({ type: 'customRecovery', drafts: [draft] });
  assert.match((await second.next('message')).text, /Could not restore/);
  assert.deepEqual([...readFileSync(path)], [0, 255]);
  await second.stop();
});

test('a text gets a page in every column and shows the one that is there', async t => {
  const { path, h } = await setup(t, 'column.checklist');
  const show = (position, preserveFocus) => h.send({ type: 'openEditor', path, viewType: 'sample.checklist',
    options: [position, { preserveFocus }] });
  show(3, true);
  const panel = await h.next('panel');
  assert.equal(panel.column, 3);
  assert.equal(panel.preserveFocus, true);
  // The window knows what is in the group beside.
  show(-2, false);
  const place = await h.next('customPlace');
  assert.deepEqual([place.ids, place.column], [[panel.id], -2]);
  h.result(place, panel.id);
  assert.deepEqual(await h.next('reveal'), { type: 'reveal', id: panel.id, column: -2, preserveFocus: false });
  show(8, true);
  h.result(await h.next('customPlace'), null);
  const second = await h.next('panel');
  assert.notEqual(second.id, panel.id);
  assert.equal(second.column, 8);
  // A copy names the tab that waits for it.
  h.send({ type: 'openEditor', path, viewType: 'sample.checklist', replaces: 'text:7' });
  const copy = await h.next('panel');
  assert.deepEqual([copy.custom.replaces, copy.column], ['text:7', undefined]);
  h.send({ type: 'dispose', id: panel.id });
  h.send({ type: 'webviewMessage', id: copy.id, message: { type: 'ready' } });
  assert.equal((await h.next('postMessage')).message.items.length, 2);
  await h.stop();
});
