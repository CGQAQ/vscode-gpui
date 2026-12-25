import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readFileSync, renameSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fsPath, launch, project } from './helpers.mjs';
import { createMixedEdits, isMixed, partsOf } from '../src/mixed-edits.mjs';
import { apart, asOneStep, sendPart, wholeEdit } from '../src/whole-edits.mjs';

/* global v, args */

/** A window with one notebook, which has unsaved text. */
async function setup(t) {
  const p = project(t), path = fsPath(join(p.root, 'plan.gpnb')), moved = fsPath(join(p.root, 'later.gpnb'));
  const seen = [], answers = {};
  let h, id, address;
  const reply = (event, value = null, ok = true) => { h.result(event, value, ok); return true; };
  const send = (op, fields) => h.send({ type: 'notebook', id, op, ...fields });
  /** What the workbench does with the edits of extensions. */
  function handle(event) {
    switch (event.type) {
      case 'editGroup':
        if (event.op !== 'part') seen.push(event.op);
        return true;
      case 'notebookEdits':
        seen.push('cells of ' + event.edits.length);
        return reply(event, event.edits.map(() => [0, 1]));
      case 'pick':
        seen.push(event.title + ': ' + event.placeholder);
        return reply(event, answers.confirm);
      case 'resourceEdit':
        for (const { operation, path: from, newPath } of event.operations) {
          seen.push(operation + ' ' + from.slice(p.root.length + 1));
          if (operation !== 'rename') continue;
          renameSync(from, newPath);
          if (from === path) send('move', { path: newPath });
        }
        return reply(event);
    }
  }
  writeFileSync(path, JSON.stringify({ cells: ['one', 'two'].map(text => ({ language: 'plaintext', text })) }));
  h = await launch(t, { ...p, handle }, resolve('../examples/notebook-extension'), resolve('test/files-fixture'));
  const next = async op => {
    const { event } = await h.next('notebook');
    assert.equal(event.op, op, JSON.stringify(event));
    return event;
  };
  const run = async (body, ...args) => {
    h.send({ type: 'command', id: 'test.files', args: [`return (${body})()`, ...args] });
    return (await h.message()).value;
  };
  send('open', { path });
  ({ id, address } = await next('opened'));
  h.send({ type: 'tabs', active: 0, tabs: [{ kind: 'notebook', id: 'a', notebookId: id, path, title: 'plan.gpnb' }] });
  send('text', { handle: 0, text: 'mine' });
  return { h, p, id, path, moved, address, send, next, run, seen, answers };
}

const look = async () => v.workspace.notebookDocuments.map(book => [book.uri.path.split('/').pop(), book.isDirty,
  book.getCells().map(cell => cell.document.getText())]);

test('an open notebook goes along when its file gets another name', async t => {
  const { h, path, moved, send, next, run } = await setup(t);
  assert.deepEqual(await run(look), [['plan.gpnb', true, ['mine', 'two']]]);
  renameSync(path, moved);
  send('move', { path: moved });
  // This comes before the extension knows the new name.
  send('text', { handle: 1, text: 'too', version: 2 });
  const { address } = await next('moved');
  assert.match(address.before, /later\.gpnb#$/);
  assert.deepEqual(await run(look), [['later.gpnb', true, ['mine', 'too']]]);
  const shown = await run(async () => {
    const cell = v.window.activeNotebookEditor?.notebook.cellAt(1).document;
    return [cell.uri.path.split('/').pop(), v.workspace.textDocuments.filter(doc => doc.uri.scheme === cell.uri.scheme).length];
  });
  assert.deepEqual(shown, ['later.gpnb', 2]);
  send('save');
  assert.equal((await next('saved')).clean, true);
  assert.deepEqual(JSON.parse(readFileSync(moved, 'utf8')).cells.map(cell => cell.text), ['mine', 'too']);
  // The old name is free.
  writeFileSync(path, '{"cells":[]}');
  send('open', { path });
  assert.deepEqual((await next('opened')).cells, []);
  await h.stop();
});

test('a deleted cell comes back under the new name', async t => {
  const { h, id, path, moved, address, send, next, run } = await setup(t);
  const show = (path, { before, after }) => h.send({
    type: 'tabs', active: 0, groups: [{ id: 1, active: 0, indices: [0] }],
    tabs: [{ kind: 'notebook', id: 'a', notebookId: id, path, cell: before + 'W0' + after, title: 'plan.gpnb' }],
  });
  const editors = () => run(async () => [v.window.activeTextEditor?.document.uri, ...v.window.visibleTextEditors.map(editor => editor.document.uri)]
    .map(uri => uri?.path.split('/').pop()));
  send('viewport', { start: 0, end: 2 });
  show(path, address);
  assert.deepEqual(await editors(), Array(3).fill('plan.gpnb'));
  send('arrange', { order: [0], cells: [] });
  assert.deepEqual(await editors(), Array(2).fill('plan.gpnb'));
  renameSync(path, moved);
  send('move', { path: moved });
  show(moved, (await next('moved')).address);
  send('arrange', { order: [0, 1], cells: [{ handle: 1, from: 1, language: 'plaintext', text: 'two', version: 2 }] });
  send('viewport', { start: 0, end: 2 });
  assert.deepEqual(await editors(), Array(3).fill('later.gpnb'));
  assert.deepEqual(await run(look), [['later.gpnb', true, ['mine', 'two']]]);
  send('save');
  await next('saved');
  await h.stop();
});

test('cells, texts and files of one edit come in their order and belong together', async t => {
  const { h, p, run, next, seen, answers } = await setup(t);
  const edit = async () => {
    const at = name => v.Uri.joinPath(v.workspace.workspaceFolders[0].uri, name), edit = new v.WorkspaceEdit();
    const cell = text => new v.NotebookCellData(v.NotebookCellKind.Code, text, 'plaintext');
    edit.set(at('plan.gpnb'), [v.NotebookEdit.insertCells(0, [cell('new')]), v.NotebookEdit.deleteCells(new v.NotebookRange(1, 2))]);
    edit.createFile(at('notes.txt'));
    edit.renameFile(at('plan.gpnb'), at('later.gpnb'));
    edit.set(at('later.gpnb'), [v.NotebookEdit.insertCells(2, [cell('last')])]);
    if (args[0]) edit.deleteFile(at('gone.txt'), undefined, { needsConfirmation: true, label: 'Cleanup' });
    return v.workspace.applyEdit(edit);
  };
  assert.equal(await run(edit), true);
  assert.deepEqual(seen.splice(0), ['open', 'cells of 1', 'create notes.txt', 'rename plan.gpnb', 'cells of 1', 'close']);
  await next('moved');
  assert.deepEqual(await run(look), [['later.gpnb', true, ['new', 'mine', 'last']]]);

  // Nothing happens before the answer.
  writeFileSync(join(p.root, 'gone.txt'), '');
  answers.confirm = 0;
  assert.equal(await run(edit, true), false);
  assert.match(seen.splice(0).join(), /^Confirm Workspace Edit: Delete .*gone\.txt$/);
  // A part that fails is the last one. Here the notebook has its other name.
  assert.equal(await run(edit), false);
  assert.deepEqual(seen, ['open', 'close']);
  await h.stop();
});

test('files before and after the cells of an edit are one step', async () => {
  const [cell, file] = [{ cellEdit: {} }, { newResource: {} }], seen = [];
  const apply = createMixedEdits({
    questions: async () => [], trusted: async () => true, send: ({ op }) => seen.push(op), applyCells: async () => true,
    applyOthers: () => asOneStep(async () => seen.push(wholeEdit())),
  });
  assert.equal(await apply([file, cell, file]), true);
  assert.equal(await apply([cell, file]), true);
  const first = seen[1];
  assert.deepEqual(seen, ['open', first, first, 'close', 'open', first + 1, 'close']);
  assert.equal(wholeEdit(), undefined);
});

test('what others change during an edit is no part of it', async () => {
  const seen = [], send = event => seen.push(event.type === 'editGroup' ? event.op + ' ' + (event.group && event.group - first) : event.type);
  let first = 0;
  await asOneStep(async () => {
    first = wholeEdit();
    seen.length = 0;
    sendPart(send, { type: 'mine' });
    await apart(async () => {
      sendPart(send, { type: 'other' });
      await asOneStep(async () => sendPart(send, { type: 'another' }), send);
    });
  }, send);
  sendPart(send, { type: 'later' });
  assert.deepEqual(seen, ['part 0', 'mine', 'part 0', 'other',
    'open 1', 'part 1', 'another', 'part 0', 'close 1', 'close 0', 'later']);
});

test('neighbors of the same sort are one part of an edit', () => {
  const [cell, text, file] = [{ cellEdit: {} }, { textEdit: {} }, { newResource: {} }];
  const inCell = { textEdit: {}, resource: { scheme: 'vscode-notebook-cell' } };
  assert.deepEqual(partsOf([cell, cell, text, file, inCell, cell]), [[cell, cell], [text, file], [inCell], [cell]]);
  assert.deepEqual([[cell, cell], [cell, text], [text, inCell], [inCell, file], [text, file]].map(isMixed), [false, true, false, true, false]);
});
