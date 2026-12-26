// Which editor a file gets by itself if extensions have notebooks for it.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const extension = resolve('test/book-kinds-fixture');

async function setup(t) {
  const p = project(t);
  const file = (name, content = 'one\ntwo\n') => {
    const path = join(p.root, name);
    writeFileSync(path, content);
    return path;
  };
  const files = { list: file('a.list'), plain: file('plain.list'), text: file('a.txt'), card: file('a.card'), bytes: file('a.bytes', Buffer.from([7, 0, 0, 9])) };
  return { h: await launch(t, p, extension), files };
}

test('a notebook opens by itself unless its type is optional or a setting names another editor', async t => {
  const { h, files } = await setup(t);
  const { types } = await h.next('editorTypes');
  assert.deepEqual(types.filter(type => type.id.startsWith('kinds.')).map(({ id, notebook = false, optional }) => [id, notebook, optional]),
    [['kinds.card', false, false], ['kinds.table', true, true], ['kinds.list', true, false], ['kinds.bytes', true, false]]);

  const ask = event => h.send({ type: 'openEditor', auto: true, ...event });
  const told = async () => { const { path, notebook, viewType } = await h.next('reopenAs'); return [path, notebook, viewType]; };
  ask({ path: files.list });
  assert.deepEqual(await told(), [files.list, true, 'kinds.list']);
  ask({ path: files.bytes, readError: 'It is binary.' });
  assert.deepEqual(await told(), [files.bytes, true, 'kinds.bytes']);
  // The window tells what the settings say.
  ask({ path: files.text, wanted: 'kinds.table' });
  assert.deepEqual(await told(), [files.text, true, 'kinds.table']);
  ask({ path: files.list, wanted: 'unknown' });
  assert.deepEqual(await told(), [files.list, true, 'kinds.list']);
  // These stay as they are: an optional type, a name that is left out, and the text editor.
  ask({ path: files.text });
  ask({ path: files.plain });
  ask({ path: files.list, wanted: 'default' });
  h.send({ type: 'document', path: files.card, languageId: 'plaintext', active: true, dirty: false, text: 'one\n', version: 1 });
  ask({ path: files.card });
  assert.equal((await h.next('panel')).custom.path, files.card);
  assert.ok(!h.pendingTypes().includes('reopenAs'));
  await h.stop();
});

test('a notebook has the type that somebody chose for it', async t => {
  const { h, files } = await setup(t);
  const open = async (path, viewType) => {
    h.send({ type: 'notebook', op: 'open', path, page: true, ...(viewType && { viewType }) });
    const { event } = await h.next('notebook');
    h.send({ type: 'notebook', op: 'close', id: event.id });
    return [event.viewType, event.cells[0].text];
  };
  assert.deepEqual(await open(files.list), ['kinds.list', 'list one']);
  assert.deepEqual(await open(files.list, 'kinds.table'), ['kinds.table', 'table one']);
  // This one isn't for such a file.
  assert.deepEqual(await open(files.list, 'kinds.bytes'), ['kinds.list', 'list one']);
  assert.deepEqual(await open(files.plain), ['kinds.table', 'table one']);
  await h.stop();
});
