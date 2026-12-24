import assert from 'node:assert/strict';
import test from 'node:test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { launch, project } from './helpers.mjs';
import { createCellFailures, FAILURES } from '../src/notebook-failures.mjs';

const cellOf = text => ({ language: 'plaintext', text });

async function setup(t, cells, settings) {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_NOTEBOOKS: '1' };
  if (settings) {
    mkdirSync(join(p.dir, 'state'), { recursive: true });
    writeFileSync(join(p.dir, 'state', 'settings.json'), JSON.stringify(settings));
  }
  const h = await launch(t, p, '../examples/notebook-extension', 'test/notebook-failure-fixture');
  const path = join(p.root, 'words.gpnb');
  writeFileSync(path, JSON.stringify({ cells }));
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { id } } = await h.next('notebook');
  const send = (op, fields) => h.send({ type: 'notebook', op, id, ...fields });
  send('focus');
  async function output(handle) {
    let previews;
    for (;;) {
      const { event } = await h.next('notebook');
      if (event.op !== 'output' || event.handle !== handle) continue;
      if (!event.preservePreview) previews = event.previews;
      if (!event.running && event.success != null) return { ...event, previews };
    }
  }
  async function answer() {
    for (;;) {
      const { event } = await h.next('notebook');
      if (event.op === 'outputData') return event;
    }
  }
  const run = async handle => {
    send('run', { handles: [handle] });
    return output(handle);
  };
  const problems = async () => (await h.next('diagnostics')).items.filter(item => item.owner === FAILURES);
  return { h, send, run, output, answer, problems };
}

test('the place where a cell failed is a problem until the cell changes', async t => {
  const { h, send, run, problems } = await setup(t, [cellOf('one\ntwo bad'), cellOf('good')]);
  assert.equal((await run(0)).success, false);
  const [problem, ...others] = await problems();
  assert.deepEqual(others, []);
  const { line, character, endLine, endCharacter, message, source, severity } = problem;
  assert.deepEqual([line, character, endLine, endCharacter], [1, 4, 1, 7]);
  assert.deepEqual([message, source, severity], ['WordError: no such word', 'Cell Execution Error', 'error']);
  assert.match(problem.path, /^vscode-notebook-cell:.*words\.gpnb#/);
  send('text', { handle: 0, text: 'one\ntwo', version: 2 });
  assert.deepEqual(await problems(), []);
  await h.stop();
});

test('the setting turns these problems off', async t => {
  const { h, run, send, answer } = await setup(t, [cellOf('bad')], { 'notebook.cellFailureDiagnostics': false });
  assert.equal((await run(0)).success, false);
  send('output', { handle: 0, action: 'copy' });
  await answer();
  assert.ok(!h.pendingTypes().includes('diagnostics'));
  await h.stop();
});

test('all outputs of a cell are copied together, and one goes to an editor of its own', async t => {
  const { h, run, send, answer } = await setup(t, [cellOf('outputs'), cellOf('alone')]);
  const { previews } = await run(0);
  assert.deepEqual(previews.map(({ text }) => text), ['first', '', '[text/html]', '[text/html]', 'third']);
  send('output', { handle: 0, action: 'copyAll' });
  assert.equal((await answer()).text, 'first\n\n<p id=two>second</p>\n\nthird');
  await run(1);
  send('output', { handle: 1, action: 'copyAll' });
  assert.equal((await answer()).text, 'alone');

  const [, , page] = previews;
  const preview = async () => {
    send('output', { handle: 0, action: 'preview', output: page.id });
    return (await answer()).part;
  };
  const [part, again] = [await preview(), await preview()];
  assert.equal(part.mime, 'text/html');
  assert.equal(Buffer.from(part.data, 'base64').toString(), '<p id=two>second</p>');
  assert.equal(part.renderer.id, page.renderer.id);
  // It is another page than the one in the notebook.
  assert.equal(new Set([page, part, again].map(({ renderer }) => renderer.token)).size, 3);
  await h.stop();
});

test('problems leave with their cells, outputs and notebooks', () => {
  const sent = [];
  let wanted = true;
  const problems = { $changeMany(owner, [[uri, markers]]) {
    assert.equal(owner, FAILURES);
    sent.push(uri + ' ' + markers.length);
  } };
  const failures = createCellFailures({ problems, isWanted: () => wanted, uriOf: (_, cell) => cell.handle });
  const place = { startLineNumber: 0, startColumn: 1, endLineNumber: 0, endColumn: 2 };
  const cell = (handle, outputs = [{}], error = { name: 'E', message: 'm', location: place }) =>
    ({ handle, outputs, internalMetadata: { lastRunSuccess: false, error } });
  const cells = [cell(0), cell(1), cell(2, [])];
  const book = { cells };
  const marked = () => cells.map(cell => failures.has(cell));
  for (const cell of cells) failures.ended(book, cell);
  assert.deepEqual(marked(), [true, true, true]);
  // The last one never had an output.
  cells[0].outputs = [];
  failures.changed(book);
  assert.deepEqual(marked(), [false, true, true]);
  book.cells = [cells[2]];
  failures.changed({ ...book });
  assert.deepEqual(marked(), [false, true, true]);
  failures.changed(book);
  assert.deepEqual(marked(), [false, false, true]);
  wanted = false;
  failures.settingsChanged();
  assert.deepEqual(marked(), [false, false, false]);
  failures.ended(book, cells[2]);
  assert.ok(!failures.has(cells[2]));
  wanted = true;
  failures.ended(book, cells[2]);
  book.closed = true;
  failures.changed(book);
  assert.ok(!failures.has(cells[2]));
  // An error without a place, or a run without one, is not a problem.
  failures.ended(book, cell(3, [{}], { message: 'm' }));
  failures.ended(book, { ...cell(4), internalMetadata: { lastRunSuccess: true } });
  assert.deepEqual(sent, ['0 1', '1 1', '2 1', '0 0', '1 0', '2 0', '2 1', '2 0']);
});
