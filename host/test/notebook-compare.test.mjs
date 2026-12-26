import assert from 'node:assert/strict';
import test from 'node:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileUri, launch, project } from './helpers.mjs';

const shows = (text, mime = 'text/plain') => [[{ mime, base64: Buffer.from(text).toString('base64') }]];
const code = (text, more) => ({ language: 'plaintext', text, ...more });
const write = (cells, metadata) => JSON.stringify({ metadata, cells });

const before = write([
  { language: 'markdown', text: '# Title' },
  code('alpha\nsecond line\nthird line\n', { metadata: { tag: 1 }, outputs: shows('one') }),
  code('beta', { outputs: shows('same') }),
  code('a long text that is gone in the other version'),
], { title: 'Old' });
const after = write([
  { language: 'markdown', text: '# Title' },
  code('alpha\nsecond line!\nthird line\n', { metadata: { tag: 2 }, outputs: shows('two') }),
  code('something else, which is only in this version'),
  code('beta', { outputs: shows('same') }),
], { title: 'New' });

async function setup(t) {
  const p = project(t);
  const h = await launch(t, p, '../examples/notebook-extension');
  const path = join(p.root, 'after.gpnb');
  writeFileSync(path, after);
  const original = fileUri(path).replace('file:', 'code-gpui-index:'), modified = fileUri(path);
  let version = 0;
  const compare = (texts = [before, after]) => {
    h.send({ type: 'notebook', op: 'compare', version: ++version, path, original, modified, texts });
    return h.next('notebookCompared');
  };
  const revert = (answer, part, item) =>
    h.send({ type: 'notebook', op: 'revert', version: answer.version, round: answer.round, item, part });
  return { h, path, compare, revert };
}

const kinds = answer => answer.items.map(({ kind, original, modified }) =>
  [kind, original?.text.split('\n')[0], modified?.text.split('\n')[0]]);

test('cells of two versions are matched, with their metadata and outputs', async t => {
  const { h, compare } = await setup(t);
  assert.equal((await h.next('notebookFiles')).patterns['*.gpnb'], 'gpui.text-notebook');
  const answer = await compare();
  assert.equal(answer.viewType, 'gpui.text-notebook');
  assert.deepEqual(answer.metadata.map(text => JSON.parse(text)), [{ title: 'Old' }, { title: 'New' }]);
  assert.deepEqual(kinds(answer), [
    ['unchanged', undefined, '# Title'],
    ['modified', 'alpha', 'alpha'],
    ['insert', undefined, 'something else, which is only in this version'],
    ['unchanged', undefined, 'beta'],
    ['delete', 'a long text that is gone in the other version', undefined],
  ]);
  const [title, changed] = answer.items;
  assert.equal(title.modified.details, undefined);
  assert.equal(changed.outputs, 'other');
  assert.deepEqual([changed.original.details, changed.modified.details], ['one', 'two']);
  assert.equal(changed.original.output || changed.original.previews[0].text, 'one');
  assert.deepEqual(JSON.parse(changed.original.metadata), { language: 'plaintext', tag: 1 });
  // A side without a file is a notebook without cells.
  const added = await compare(['', after]);
  assert.deepEqual(new Set(added.items.map(item => item.kind)), new Set(['insert']));
  assert.match((await compare(['no notebook', after])).error, /JSON/);
  await h.stop();
});

test('two neighbors that changed places and equal cells are easy to follow', async t => {
  const { h, compare } = await setup(t);
  const [one, two] = [code('the first of two cells'), code('and here is another one')];
  const swapped = await compare([write([one, two]), write([two, one])]);
  assert.deepEqual(kinds(swapped).map(([kind]) => kind).sort(), ['delete', 'insert', 'unchanged']);
  const same = await compare([write([one, one, two]), write([one, one, two])]);
  assert.deepEqual(same.items.map(item => item.kind), ['unchanged', 'unchanged', 'unchanged']);
  await h.stop();
});

test('an open notebook is compared as it is, and its parts come back from the original', async t => {
  const { h, path, compare, revert } = await setup(t);
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { id, cells } } = await h.next('notebook');
  h.send({ type: 'notebook', op: 'text', id, handle: cells[1].handle, text: 'alpha\nunsaved\nthird line\n' });
  let answer = await compare();
  assert.equal(answer.items[1].modified.text, 'alpha\nunsaved\nthird line\n');
  // What the file would get, for a comparison of the texts.
  h.send({ type: 'notebook', op: 'contents', id, other: 'copied' });
  const { event: contents } = await h.next('notebook');
  assert.deepEqual([contents.op, contents.other], ['contents', 'copied']);
  assert.deepEqual(JSON.parse(contents.text).cells.map(cell => cell.text.split('\n')[1]), [undefined, 'unsaved', undefined, undefined]);
  assert.equal(readFileSync(path, 'utf8'), after);

  const accept = async () => {
    const request = await h.next('notebookEdits');
    h.result(request, [[{ start: 1, end: 2 }]]);
    answer = await h.next('notebookCompared');
    return request.edits[0];
  };
  const stale = answer;
  revert(answer, 'input', 1);
  const { splices: [splice] } = await accept();
  assert.deepEqual([splice.index, splice.count, splice.cells[0].text], [1, 1, 'alpha\nsecond line\nthird line\n']);
  assert.equal(splice.cells[0].previews?.[0]?.text || splice.cells[0].output, 'two');
  assert.equal(answer.round, stale.round + 1);
  assert.equal(answer.items[1].modified.text, answer.items[1].original.text);

  revert(answer, 'outputs', 1);
  await accept();
  assert.equal(answer.items[1].outputs, 'same');
  revert(answer, 'metadata', 1);
  await accept();
  assert.equal(answer.items[1].kind, 'unchanged');
  // No view shows the metadata of the notebook, but the workbench can take
  // that back and do it again.
  const [original, changed] = answer.metadata;
  assert.notEqual(original, changed);
  revert(answer, 'notebook', 0);
  assert.deepEqual((await h.next('notebook')).event, { id, op: 'metadata', step: 0 });
  answer = await h.next('notebookCompared');
  assert.deepEqual(answer.metadata, [original, original]);
  for (const undo of [true, false]) {
    h.send({ type: 'notebook', op: 'metadata', id, step: 0, undo });
    answer = await h.next('notebookCompared');
    assert.deepEqual(answer.metadata, [original, undo ? changed : original]);
  }

  // An answer that is not the last one could mean other cells.
  revert(stale, 'input', 1);
  assert.match((await h.next('error')).text, /changed since it was compared/);
  // Nothing is saved before the user wants it.
  assert.equal(readFileSync(path, 'utf8'), after);
  h.send({ type: 'notebook', op: 'forget', version: answer.version });
  await h.stop('Error: The notebook changed since it was compared.');
});

test('a notebook that is not open is opened behind the comparison when a part comes back', async t => {
  const { h, compare, revert } = await setup(t);
  const answer = await compare();
  revert(answer, 'input', 1);
  const opened = await h.next('notebook');
  assert.deepEqual([opened.event.op, opened.event.background], ['opened', true]);
  h.result(opened, true);
  const request = await h.next('notebookEdits');
  assert.equal(request.edits[0].splices[0].cells[0].text, 'alpha\nsecond line\nthird line\n');
  h.result(request, [[{ start: 1, end: 2 }]]);
  assert.equal((await h.next('notebookCompared')).items[1].modified.text, 'alpha\nsecond line\nthird line\n');
  await h.stop();
});
