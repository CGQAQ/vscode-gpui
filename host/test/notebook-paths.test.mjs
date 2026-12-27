import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const kind = 'paths.cards';

async function open(t, tasks) {
  const p = project(t), path = join(p.root, 'plan.cards');
  writeFileSync(path, 'one\ntwo\n');
  if (tasks) {
    mkdirSync(join(p.root, '.vscode'));
    writeFileSync(join(p.root, '.vscode', 'tasks.json'), JSON.stringify({ version: '2.0.0', tasks }));
  }
  const h = await launch(t, p, 'test/notebook-paths-fixture');
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { id } } = await h.next('notebook');
  const tab = { id: 'book', kind: 'notebook', title: 'plan.cards', path, viewType: kind, notebookId: id };
  h.send({ type: 'tabs', active: 0, tabs: [tab], groups: [{ id: 1, active: 0, indices: [0] }] });
  h.send({ type: 'notebook', id, op: 'focus' });
  return { p, h, id, path, tab };
}

test('the title of a notebook has entries of extensions, which get its address', async t => {
  const { h, path, tab } = await open(t);
  let menu;
  do menu = await h.next('menus'); while (!menu.title.length);
  assert.deepEqual(menu.title.map(entry => entry.id), ['paths.show', 'paths.more']);
  const press = (command, changes) => h.send({ type: 'editorTitleCommand', command, groupId: 2, mask: 1, resource: path, ...changes });
  // Another file is in front now, or the entry isn't there.
  press('paths.more', { resource: join(path, '..', 'other.cards') });
  press('paths.more', { resource: undefined });
  press('paths.gone');
  press('paths.show');
  assert.deepEqual(await h.message(), ['show', 'plan.cards', { groupId: 2 }]);
  // The menu of its tab knows the type as well.
  const clicked = { ...tab, groupId: 1, editorIndex: 0, groupSize: 1, groupCount: 1, preview: false, pinned: false, dirty: false };
  h.send({ type: 'tabMenu', id: 1, tab: clicked });
  assert.deepEqual((await h.next('tabMenu')).items.map(entry => entry.id), ['paths.more']);
  await h.stop();
});

test('pictures, sounds, videos and PDFs have such entries too', async t => {
  const { p, h, tab } = await open(t);
  const path = join(p.root, 'photo.png');
  const picture = { id: 'image:3', kind: 'custom', title: 'photo.png', path, viewType: 'imagePreview.previewEditor' };
  h.send({ type: 'tabs', active: 1, tabs: [tab, picture], groups: [{ id: 1, active: 1, indices: [0, 1] }] });
  let menu;
  do menu = await h.next('menus'); while (menu.panel !== picture.id);
  assert.deepEqual(menu.title.map(entry => entry.id), ['paths.picture']);
  assert.deepEqual([menu.path, menu.virtualUri, menu.notebook], [undefined, undefined, undefined]);
  const press = panel => h.send({ type: 'editorTitleCommand', command: 'paths.picture', groupId: 1, mask: 1, panel });
  press('image:4');
  press(picture.id);
  assert.deepEqual(await h.message(), ['picture', 'photo.png', { groupId: 1 }]);
  await h.stop();
});

test('variables of tasks mean the notebook in front, an image, or the newer side of a comparison', async t => {
  const { p, h, tab } = await open(t, [{ label: 'File', type: 'process', command: process.execPath, args: ['-v', '${fileBasename}'] }]);
  async function named() {
    h.send({ type: 'task', op: 'pick' });
    const list = await h.next('pick');
    h.result(list, list.items.find(item => item.label === 'File').handle);
    const review = await h.next('taskConfirm');
    h.result(review, false);
    return review.command.at(-1);
  }
  assert.equal(await named(), 'plan.cards');
  const file = join(p.root, 'picture.png'), other = join(p.root, 'after.txt');
  for (const next of [
    { id: 'picture', kind: 'custom', title: 'picture.png', path: file, viewType: 'imagePreview.previewEditor' },
    { id: 'compared', kind: 'diff', title: 'both', original: file, modified: other },
  ]) {
    h.send({ type: 'tabs', active: 1, tabs: [tab, next], groups: [{ id: 1, active: 1, indices: [0, 1] }] });
    assert.equal(await named(), basename(next.modified ?? next.path));
  }
  await h.stop();
});
