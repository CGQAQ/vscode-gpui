import assert from 'node:assert/strict';
import test from 'node:test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const examples = '../examples/notebook-extension';

/** A workbench with one notebook, whose editors it can open and close. */
async function open(t, ...extensions) {
  const p = project(t);
  const h = await launch(t, p, examples, ...extensions);
  const path = join(p.root, 'plan.gpnb');
  writeFileSync(path, JSON.stringify({ cells: ['one', 'two', 'three', 'four'].map(text => ({ language: 'plaintext', text })) }));
  h.send({ type: 'notebook', op: 'open', path });
  const { event } = await h.next('notebook');
  const { id, viewType, cells, address } = event;
  const send = (op, view, data = {}) => h.send({ type: 'notebook', op, id, view, ...data });
  const key = handle => handle === undefined ? undefined : address.before + 'W' + handle + address.after;
  /** Which editors are in the groups. A star stands for the active one. */
  const show = (...groups) => choose([], ...groups);
  /** The same with the cells that are chosen in them. */
  const choose = (chosen, ...groups) => {
    const names = groups.map(name => name.replace('*', ''));
    h.send({ type: 'tabs', active: groups.findIndex(name => name.endsWith('*')),
      tabs: names.map((view, i) => ({ id: 'notebook:' + view, cell: key(chosen[i]), notebookId: id, view, kind: 'notebook', title: 'plan.gpnb', path, viewType })),
      groups: names.map((_, i) => ({ id: i + 1, active: i, indices: [i] })) });
  };
  const ask = async (...args) => {
    h.send({ type: 'command', id: 'test.editors', args });
    return h.message();
  };
  return { h, id, path, cells, key, send, show, choose, ask, other: id + ':1' };
}
const fixture = 'test/notebook-editors-fixture';
const ranges = (...starts) => starts.map(start => ({ start, end: start + 1 }));

test('each editor of a notebook has its own selections, ranges and column', async t => {
  const { h, id, other, send, show, ask } = await open(t, fixture);
  show(id + '*');
  send('viewport', id, { start: 0, end: 2 });
  await ask();
  send('editor', other, { selections: ranges(0) });
  send('viewport', other, { start: 1, end: 4 });
  show(id, other + '*');
  let now = await ask();
  assert.deepEqual(now.all, [{ column: 1, selections: [[0, 1]], visible: [[0, 2]] },
    { column: 2, selections: [[0, 1]], visible: [[1, 4]] }]);
  assert.deepEqual(now.active, now.all[1]);
  assert.equal(now.same, 1);
  assert.equal(now.tabs, 2);
  assert.deepEqual(now.events, [['visible', [1, 2]], ['active', 2]]);

  send('select', other, { selections: ranges(2) });
  now = await ask();
  assert.deepEqual(now.events, [['selections', 2, [[2, 3]]]]);
  assert.deepEqual(now.all.map(({ selections }) => selections), [[[0, 1]], [[2, 3]]]);

  // Extensions can turn to the one that is not active.
  h.send({ type: 'command', id: 'test.editorsSelect', args: [1, 3] });
  assert.deepEqual((await h.next('notebook')).event,
    { op: 'position', id, view: id, cell: 3, select: true, selections: ranges(3) });
  assert.deepEqual((await h.next('notebook')).event, { op: 'position', id, view: id, cell: 0, select: false });
  assert.deepEqual((await h.message()).all.map(({ selections }) => selections), [[[3, 4]], [[2, 3]]]);

  // The first editor closes, and the notebook stays open in the other one.
  send('editorGone', id);
  show(other + '*');
  now = await ask();
  assert.deepEqual(now.all, [{ column: 1, selections: [[2, 3]], visible: [[1, 4]] }]);
  assert.deepEqual(now.active, now.all[0]);
  assert.deepEqual(now.events.filter(([what]) => what !== 'selections'), [['visible', [1]]]);
  await h.stop();
});

test('showNotebookDocument gives the editor that the workbench opened', async t => {
  const { h, id, other, send, show } = await open(t, fixture);
  show(id + '*');
  h.send({ type: 'command', id: 'test.editorsShow', args: [2, 1] });
  const request = await h.next('notebook');
  assert.equal(request.event.op, 'reveal');
  assert.equal(request.event.column, 1);
  assert.deepEqual(request.event.selections, ranges(1));
  send('editor', other, { selections: ranges(1) });
  show(id, other + '*');
  h.result(request, { view: other });
  const now = await h.message();
  assert.deepEqual(now.shown, { column: 2, selections: [[1, 2]], visible: [[0, 4]] });
  assert.deepEqual(now.all[0].selections, [[0, 1]]);
  assert.deepEqual(now.active, now.shown);
  await h.stop();
});

test('the chosen cell is the active text editor', async t => {
  const { h, id, cells, key, other, send, show, choose, ask } = await open(t, fixture);
  show(id + '*');
  assert.equal((await ask()).text, undefined);
  choose([0], id + '*');
  assert.equal((await ask()).text, 'one');
  send('editor', other, { selections: ranges(0) });
  choose([0, 0], id, other + '*');
  assert.equal((await ask()).text, 'one');

  // Both editors show the cell, and the cursor is that of the active one.
  h.send({ type: 'command', id: 'test.editorsType', args: ['!'] });
  const cursor = await h.next('selection'), at = { line: 0, character: 3 };
  assert.deepEqual([cursor.path, cursor.tabId], [key(0), 'notebook:' + other]);
  assert.deepEqual([cursor.anchor, cursor.activePosition], [at, at]);
  const typed = await h.next('edit');
  assert.deepEqual([typed.path, typed.version, typed.text], [key(0), cells[0].version, 'one!']);
  send('text', undefined, { handle: 0, text: 'one!', version: cells[0].version + 1 });
  h.result(typed, true);
  const now = await h.message();
  assert.equal(now.typed, true);
  assert.equal(now.text, 'one!');

  // A formatted text has no editor.
  choose([1, undefined], id, other + '*');
  assert.equal((await ask()).text, undefined);
  await h.stop();
});

test('a notebook with a new name keeps its editors', async t => {
  const { h, id, path, other, send, show, ask } = await open(t, fixture);
  send('editor', other, { selections: ranges(2) });
  show(id, other + '*');
  await ask();
  send('move', undefined, { path: path.replace('plan', 'goal') });
  assert.equal((await h.next('notebook')).event.op, 'moved');
  const now = await ask();
  assert.deepEqual(now.all.map(({ column, selections }) => [column, selections]), [[1, [[0, 1]]], [2, [[2, 3]]]]);
  assert.deepEqual(now.active, now.all[1]);
  await h.stop();
});

test('an output has a page in each editor, and messages know which one', async t => {
  const p = project(t);
  const h = await launch(t, p, examples, resolve('test/notebook-renderer-fixture'));
  const path = join(p.root, 'pages.gpnb');
  const chart = { mime: 'application/vnd.test.chart', base64: Buffer.from('{"title":"a","value":1}').toString('base64') };
  writeFileSync(path, JSON.stringify({ cells: [{ language: 'plaintext', text: 'a', outputs: [[chart]] }] }));
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { id, cells } } = await h.next('notebook');
  const { token } = cells[0].previews[0].renderer, other = id + ':1';
  const send = (op, view, message) => h.send({ type: 'notebook', op, id, view, token, rendererId: 'test.chart', message });
  h.send({ type: 'notebook', op: 'editor', id, view: other, selections: ranges(0) });
  send('rendererReady', id);
  send('rendererMessage', other, 'too early');
  send('rendererReady', other);
  for (const view of [id, other]) {
    send('rendererMessage', view, view);
    assert.deepEqual((await h.next('notebook')).event,
      { op: 'rendererMessage', id, view, token, rendererId: 'test.chart', message: { echo: view, notebook: path } });
  }
  // The page of one editor is gone, and the other one still works.
  send('rendererFailed', other);
  send('rendererMessage', other, 'gone');
  send('rendererMessage', id, 'stays');
  assert.equal((await h.next('notebook')).event.message.echo, 'stays');
  await h.stop();
});

test('another form of an output only shows in the editor where it was chosen', async t => {
  const p = project(t);
  const h = await launch(t, p, examples, resolve('test/notebook-renderer-fixture'));
  const path = join(p.root, 'forms.gpnb');
  const item = (mime, text) => ({ mime, base64: Buffer.from(text).toString('base64') });
  const output = [item('application/vnd.test.chart', '{"title":"a","value":1}'), item('text/markdown', '**bold**'), item('text/plain', 'plain')];
  writeFileSync(path, JSON.stringify({ cells: [{ language: 'plaintext', text: 'a', outputs: [output] }] }));
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { id, cells: [cell] } } = await h.next('notebook');
  const [{ id: name, choices, mime, renderer }] = cell.previews;
  assert.deepEqual([choices, mime], [3, 'application/vnd.test.chart']);
  const left = id, right = id + ':1', third = id + ':2';
  const send = (op, view, data) => h.send({ type: 'notebook', op, id, view, ...data });
  const open = (view, like) => send('editor', view, { selections: ranges(0), like });
  const act = (view, action) => send('output', view, { handle: 0, action, output: name });
  const copy = async view => {
    act(view, 'copy');
    return (await h.next('notebook')).event.text;
  };
  /** Choose a form, and tell which one was active before. */
  const pick = async (view, label) => {
    act(view, 'pick');
    const menu = await h.next('pick');
    h.result(menu, menu.items.find(item => item.label === label).handle);
    const { event } = await h.next('notebook');
    assert.deepEqual([event.op, event.view, event.handle, event.part.id], ['presented', view, 0, name]);
    return [menu.items.filter(item => item.picked).map(item => item.label), event.part];
  };
  open(right, left);
  let [before, part] = await pick(right, 'text/plain');
  assert.deepEqual([before, part.mime, part.text, part.choices], [[mime], 'text/plain', 'plain', 3]);
  assert.equal(part.renderer, undefined);
  [before, part] = await pick(left, 'text/markdown');
  assert.deepEqual([before, part.mime, part.data], [[mime], 'text/markdown', output[1].base64]);
  // Nobody shows the page any more.
  send('rendererReady', left, { token: renderer.token, rendererId: 'test.chart' });
  send('rendererMessage', left, { token: renderer.token, rendererId: 'test.chart', message: 'gone' });
  // A new editor looks like the one that it comes from.
  open(third, right);
  assert.deepEqual([await copy(left), await copy(right), await copy(third)], ['**bold**', 'plain', 'plain']);
  [before] = await pick(third, mime);
  assert.deepEqual(before, ['text/plain']);

  // When the output is drawn again, all editors show what was chosen last.
  mkdirSync(join(p.dir, 'state'), { recursive: true });
  writeFileSync(join(p.dir, 'state', 'settings.json'), JSON.stringify({ 'notebook.displayOrder': ['text/latex'] }));
  let event;
  do ({ event } = await h.next('notebook')); while (event.op !== 'output');
  assert.equal(event.previews[0].mime, mime);
  assert.deepEqual([await copy(left), await copy(right), await copy(third)], Array(3).fill('**bold**'));
  await h.stop();
});
