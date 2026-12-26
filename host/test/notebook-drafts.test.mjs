import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileUri, launch, project } from './helpers.mjs';

const extension = resolve('../examples/notebook-extension');
const png = [{ mime: 'image/png', base64: 'AAH/' }];

function setup(t, settings) {
  const p = project(t), path = join(p.root, 'a book.gpnb'), kept = join(p.dir, 'session/notebooks');
  if (settings) {
    mkdirSync(join(p.dir, 'state'), { recursive: true });
    writeFileSync(join(p.dir, 'state/settings.json'), JSON.stringify(settings));
  }
  writeFileSync(path, JSON.stringify({ metadata: { title: 'A' }, cells: [
    { language: 'markdown', text: 'heading', metadata: { opaque: 3 } },
    { language: 'plaintext', text: 'first', order: 7, outputs: [png] },
  ] }));
  return {
    path, kept, disk: () => JSON.parse(readFileSync(path, 'utf8')),
    async start(drafts) {
      const h = await launch(t, p, extension);
      let id;
      const send = (op, fields) => h.send({ type: 'notebook', id, op, ...fields });
      const next = async op => {
        const { event } = await h.next('notebook');
        assert.equal(event.op, op, JSON.stringify(event));
        id ??= event.id;
        return event;
      };
      if (drafts) send('drafts', { files: drafts });
      return { h, send, next, async draft(count, name = `${id}-${count}.part`) {
        send('draft', { count, file: join(kept, name) });
        const event = await next('drafted');
        assert.equal(event.count, count);
        return event;
      } };
    },
  };
}

const texts = book => book.cells.map(cell => cell.text);
const head = file => JSON.parse(readFileSync(file, 'utf8').split('\n', 1)[0]);

/** Change the notebook, and end the host without a save. */
async function leave(s) {
  const { h, send, next, draft } = await s.start();
  send('open', { path: s.path });
  await next('opened');
  send('arrange', { order: [1, 0], cells: [] });
  send('arrange', { order: [2, 1, 0], cells: [{ handle: 2, language: 'plaintext', markup: false, text: 'new' }] });
  send('text', { handle: 1, text: 'first\nchanged' });
  const { file, error } = await draft(3);
  assert.equal(error, undefined);
  await h.stop();
  return [{ uri: head(file).uri, file }];
}

test('What is not saved in a notebook comes back with its cells, their order, metadata and outputs', async t => {
  const s = setup(t), before = readFileSync(s.path, 'utf8');
  const drafts = await leave(s);
  const { uri, path, viewType, version } = head(drafts[0].file);
  assert.deepEqual({ uri, path, viewType, version }, { uri: fileUri(s.path), path: s.path, viewType: 'gpui.text-notebook', version: 1 });
  assert.equal(readFileSync(s.path, 'utf8'), before);

  const { h, send, next } = await s.start(drafts);
  send('open', { path: s.path, page: true });
  const book = await next('opened');
  assert.deepEqual([book.dirty, book.draft, book.path, book.page], [true, drafts[0].file, s.path, true]);
  assert.deepEqual(texts(book), ['new', 'first\nchanged', 'heading']);
  assert.equal(book.cells[1].output, '[image/png]');
  // Undo in the workbench can't know that this is what the file has.
  send('clean', { revision: book.revision });
  send('save');
  assert.equal((await next('saved')).clean, true);
  const { metadata, cells } = s.disk();
  assert.deepEqual(metadata, { title: 'A' });
  assert.deepEqual(cells.map(cell => cell.text), texts(book));
  assert.deepEqual([cells[1].order, cells[1].outputs, cells[2].metadata], [7, [png], { opaque: 3 }]);
  // The next time, the file is what counts.
  send('close');
  send('open', { path: s.path });
  const again = await h.next('notebook');
  assert.deepEqual([again.event.dirty, again.event.draft], [false, undefined]);
  await h.stop();
});

test('A file that changed since is not overwritten without a question', async t => {
  const s = setup(t), drafts = await leave(s);
  writeFileSync(s.path, '{"cells":[]}');
  const { h, send, next } = await s.start(drafts);
  send('open', { path: s.path });
  assert.equal(texts(await next('opened')).length, 3);
  send('save');
  const failed = await next('failed');
  assert.match(failed.message, /changed on disk/);
  assert.equal(failed.newer, true);
  assert.deepEqual(s.disk(), { cells: [] });
  send('save', { overwrite: true });
  assert.equal((await next('saved')).clean, true);
  assert.equal(s.disk().cells.length, 3);
  await h.stop();
});

test('A notebook whose file is gone comes back too, and saving makes the file again', async t => {
  const s = setup(t), drafts = await leave(s);
  rmSync(s.path);
  const { h, send, next } = await s.start(drafts);
  send('open', { path: s.path, page: true });
  assert.equal((await next('opened')).dirty, true);
  send('save');
  assert.equal((await next('saved')).clean, true);
  assert.equal(s.disk().cells[0].text, 'new');
  await h.stop();
});

test('A file that has the same by now leaves nothing to save', async t => {
  const s = setup(t), drafts = await leave(s);
  const { file } = drafts[0], bytes = readFileSync(file);
  writeFileSync(s.path, bytes.subarray(bytes.indexOf('\n') + 1));
  const { h, send, next } = await s.start(drafts);
  send('open', { path: s.path });
  const book = await next('opened');
  assert.deepEqual([book.dirty, book.draft, texts(book)[0]], [false, file, 'new']);
  await h.stop();
});

test('Untitled notebooks keep their name, and a new one gets another', async t => {
  const s = setup(t);
  let { h, send, next, draft } = await s.start();
  send('new');
  assert.equal((await next('opened')).title, 'Untitled-1.gpnb');
  send('arrange', { order: [0], cells: [{ handle: 0, language: 'plaintext', markup: false, text: 'new' }] });
  const { file } = await draft(1);
  const uri = 'untitled:Untitled-1.gpnb?gpui.text-notebook';
  assert.equal(head(file).uri, uri);
  assert.equal(head(file).path, undefined);
  await h.stop();
  ({ h, send, next } = await s.start([{ uri, file }]));
  send('new');
  assert.equal((await next('opened')).title, 'Untitled-2.gpnb');
  send('open', { path: file, page: true });
  const book = await next('opened');
  assert.deepEqual([book.untitledUri, book.title, book.dirty, book.draft, book.path, texts(book)],
    [uri, 'Untitled-1.gpnb', true, file, undefined, ['new']]);
  await h.stop();
});

test('Nothing is written for outputs that are too large, unless the setting allows it', async t => {
  const large = [{ mime: 'text/plain', base64: Buffer.alloc(3000, 'a').toString('base64') }];
  for (const [limit, error] of [[2, 'Notebook too large to backup'], [0, undefined]]) {
    const s = setup(t, { 'notebook.backup.sizeLimit': limit });
    writeFileSync(s.path, JSON.stringify({ cells: [{ language: 'plaintext', text: '', outputs: [large] }] }));
    const { h, send, next, draft } = await s.start();
    send('open', { path: s.path });
    await next('opened');
    send('text', { handle: 0, text: 'a' });
    assert.equal((await draft(1)).error, error);
    await h.stop();
  }
});

test('A notebook goes back to what its file has, and keeps the cells that are the same', async t => {
  const s = setup(t);
  const { h, send, next } = await s.start();
  send('open', { path: s.path });
  await next('opened');
  const file = s.disk();
  send('text', { handle: 1, text: 'mine' });
  file.cells.push({ language: 'plaintext', text: 'theirs' });
  file.metadata.title = 'B';
  writeFileSync(s.path, JSON.stringify(file));
  send('reload');
  const request = await h.next('notebookEdits');
  const [{ splices }] = request.edits;
  assert.deepEqual(splices.map(({ index, count, cells }) => [index, count, cells.map(cell => cell.text)]),
    [[1, 1, ['first', 'theirs']]]);
  h.result(request, [[{ start: 0, end: 1 }]]);
  const { revision } = await next('reverted');
  send('save');
  assert.deepEqual(await next('saved'), { id: request.edits[0].id, op: 'saved', revision, clean: true });
  assert.equal(s.disk().metadata.title, 'B');
  assert.deepEqual(s.disk().cells.map(cell => cell.text), ['heading', 'first', 'theirs']);
  await h.stop();
});

test('Cells whose text is the same stay, and get the outputs and metadata of the file', async t => {
  const s = setup(t);
  const { h, send, next } = await s.start();
  send('open', { path: s.path });
  await next('opened');
  const file = s.disk();
  const [heading, first] = file.cells;
  heading.metadata = { opaque: 4 };
  first.outputs = [[{ mime: 'text/plain', base64: Buffer.from('done').toString('base64') }]];
  file.cells = [{ language: 'plaintext', text: 'new' }, heading, { language: 'plaintext', text: 'between' }, first];
  writeFileSync(s.path, JSON.stringify(file));
  send('follow');
  const request = await h.next('notebookEdits');
  const [edit] = request.edits;
  assert.deepEqual([edit.still, edit.before], [true, [0, 1]]);
  assert.deepEqual(edit.splices.map(({ index, count, cells }) => [index, count, cells.map(cell => cell.text)]),
    [[0, 0, ['new']], [1, 0, ['between']]]);
  h.result(request, [[{ start: 1, end: 2 }]]);
  const shown = await next('output');
  assert.deepEqual([shown.handle, shown.output, shown.dirty], [1, 'done', false]);
  const { revision } = await next('reverted');
  send('save');
  assert.deepEqual(await next('saved'), { id: edit.id, op: 'saved', revision, clean: true });
  assert.deepEqual(s.disk().cells.map(({ text, metadata, outputs }) => [text, metadata?.opaque, outputs?.length ?? 0]),
    [['new', undefined, 0], ['heading', 4, 0], ['between', undefined, 0], ['first', undefined, 1]]);
  await h.stop();
});

test('A notebook follows its file, but never loses what is not saved', async t => {
  const s = setup(t);
  const { h, send, next } = await s.start();
  send('open', { path: s.path });
  await next('opened');
  const change = text => {
    const file = s.disk();
    file.cells.push({ language: 'plaintext', text });
    writeFileSync(s.path, JSON.stringify(file));
  };
  // Nothing is new, so nothing happens. A file that nobody can read yet is no reason for a message.
  send('follow');
  await delay(400);
  change('theirs');
  send('follow');
  const request = await h.next('notebookEdits');
  assert.deepEqual(request.edits[0].splices.map(({ index, count, cells }) => [index, count, cells.map(cell => cell.text)]),
    [[2, 0, ['theirs']]]);
  h.result(request, [[{ start: 0, end: 1 }]]);
  await next('reverted');
  const whole = s.disk();
  writeFileSync(s.path, '{"cells": [');
  send('follow');
  await delay(400);
  assert.ok(!h.pendingTypes().some(type => ['message', 'error', 'notebook'].includes(type)), h.pendingTypes().join());
  writeFileSync(s.path, JSON.stringify(whole));

  // The workbench may not have the cells free, or there are changes.
  change('later');
  send('follow');
  const refused = await h.next('notebookEdits');
  h.result(refused, null, false);
  await next('behind');
  send('text', { handle: 1, text: 'mine' });
  send('follow');
  await next('behind');
  send('save');
  assert.equal((await next('failed')).newer, true);
  assert.deepEqual(s.disk().cells.map(cell => cell.text), ['heading', 'first', 'theirs', 'later']);
  await h.stop();
});
