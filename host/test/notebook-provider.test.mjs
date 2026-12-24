import assert from 'node:assert/strict';
import test from 'node:test';
import { join } from 'node:path';
import { launch, project } from './helpers.mjs';

const address = 'shelf://birds/old/nest%20box.gpnb';

async function setup(t, p = project(t)) {
  const h = await launch(t, p, '../examples/notebook-extension', 'test/notebook-provider-fixture');
  const ask = step => h.send({ type: 'command', id: 'shelf.run', args: [step] });
  const run = step => { ask(step); return h.message(); };
  const shown = async () => {
    const opened = await h.next('notebook'), { id, untitledUri: uri, viewType, title } = opened.event;
    h.send({ type: 'tabs', active: 0, tabs: [{ id: 'notebook:' + id, notebookId: id, kind: 'notebook', title, uri, viewType }] });
    h.result(opened);
    return opened.event;
  };
  return { h, ask, run, shown };
}

test('a notebook opens from the file system of an extension and is saved there', async t => {
  const { h, ask, run, shown } = await setup(t);
  assert.equal(await run('open'), 'oak');
  assert.deepEqual(await run('state'), { uri: address, dirty: false, untitled: false, type: 'gpui.text-notebook', writes: [], active: false });
  ask('show');
  const { path, untitledUri, title, provided, dirty, cells } = await shown();
  assert.deepEqual([path, untitledUri, title, provided, dirty, cells.map(cell => cell.text)], [undefined, address, 'nest box.gpnb', true, false, ['oak']]);
  assert.equal(await h.message(), null);
  assert.equal((await run('state')).tab, address);
  ask('insert');
  const edits = await h.next('notebookEdits');
  h.result(edits, [[{ start: 0, end: 1 }]]);
  assert.equal(await h.message(), true);
  assert.equal((await run('state')).dirty, true);
  assert.equal(await run('save'), true);
  assert.deepEqual(await run('stored'), ['oak', 'elm']);
  const saved = await run('state');
  assert.deepEqual([saved.dirty, saved.writes], [false, ['/old/nest box.gpnb']]);
  assert.equal(await run('saveUri'), address);
  assert.ok(!h.pendingTypes().includes('saveAsRequest'));
  await h.stop();
});

test('an open notebook goes along with its file there, and closes with it', async t => {
  const { ask, h, run, shown } = await setup(t);
  ask('show');
  const { id } = await shown();
  await h.message();
  ask('insert');
  h.result(await h.next('notebookEdits'), [[{ start: 0, end: 1 }]]);
  assert.equal(await h.message(), true);
  // The next part of the edit finds the notebook under its new name.
  ask('rename');
  h.result(await h.next('notebookEdits'), [[{ start: 0, end: 1 }]]);
  assert.equal(await h.message(), true);
  let event;
  do { ({ event } = await h.next('notebook')); } while (event.op !== 'moved');
  const to = 'shelf://birds/new/twig.gpnb';
  assert.deepEqual([event.id, event.uri, event.title], [id, to, 'twig.gpnb']);
  assert.ok(event.address.before.includes('/new/twig.gpnb'));
  const { uri, dirty, active } = await run('state');
  assert.deepEqual([uri, dirty, active], [to, true, true]);
  assert.equal(await run('save'), true);
  assert.deepEqual(await run('all'), [['/new/twig.gpnb', ['yew', 'oak', 'elm']]]);
  ask('remove');
  h.result(await h.next('pick'), 1);
  const close = await h.next('closeTabs');
  assert.deepEqual(close.ids, ['notebook:' + id]);
  h.result(close);
  assert.equal(await h.message(), true);
  await h.stop();
});

test('saving there does not overwrite what somebody else wrote, or a file that is read-only', async t => {
  const { ask, h, run, shown } = await setup(t);
  ask('with');
  await shown();
  await h.message();
  await run('other');
  assert.match((await run('save')).error, /changed on disk/);
  await run('lock');
  assert.match((await run('save')).error, /read-only/);
  assert.deepEqual(await run('stored'), ['ash']);
  assert.match((await run('unknown')).error, /No contributed notebook type matches list.txt/);
  await h.stop();
});

test('what is not saved there comes back, and the next save tells what somebody else wrote', async t => {
  const p = project(t), first = await setup(t, p), file = join(p.dir, 'session/notebooks/nest.part');
  first.ask('show');
  const { id } = await first.shown();
  await first.h.message();
  first.ask('insert');
  first.h.result(await first.h.next('notebookEdits'), [[{ start: 0, end: 1 }]]);
  await first.h.message();
  first.h.send({ type: 'notebook', id, op: 'draft', count: 1, file });
  let event;
  while (event?.op !== 'drafted') ({ event } = await first.h.next('notebook'));
  assert.deepEqual([event.file, event.error], [file, undefined]);
  await first.h.stop();

  const { h, run } = await setup(t, p), files = [{ uri: address, file }];
  const next = async () => (await h.next('notebook')).event;
  await run('other');
  h.send({ type: 'notebook', op: 'drafts', files });
  h.send({ type: 'notebook', op: 'open', path: file, page: true });
  const book = await next();
  assert.deepEqual([book.op, book.untitledUri, book.title, book.provided, book.dirty, book.draft, book.cells.map(cell => cell.text)],
    ['opened', address, 'nest box.gpnb', true, true, file, ['oak', 'elm']]);
  const send = (op, fields) => h.send({ type: 'notebook', id: book.id, op, ...fields });
  send('save');
  const failed = await next();
  assert.deepEqual([failed.op, failed.newer], ['failed', true]);
  assert.deepEqual(await run('stored'), ['ash']);
  send('save', { overwrite: true });
  assert.equal((await next()).clean, true);
  assert.deepEqual(await run('stored'), ['oak', 'elm']);
  await h.stop();
});

test('the address of a cell opens its notebook', async t => {
  const { h, ask, shown } = await setup(t);
  ask('cell');
  assert.equal((await shown()).cell, 0);
  const opened = await h.next('open');
  assert.match(opened.path, /^vscode-notebook-cell:.*nest/);
  h.result(opened);
  assert.equal(await h.message(), null);
  await h.stop();
});

test('an address without a file makes a new notebook, and commands convert notebooks', async t => {
  const { h, run } = await setup(t);
  assert.deepEqual(await run('named'), ['untitled:Twigs.gpnb', true, 'gpui.text-notebook', 0]);
  assert.deepEqual(await run('convert'), [true, ['fir']]);
  await h.stop();
});
