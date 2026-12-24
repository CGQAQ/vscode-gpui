import assert from 'node:assert/strict';
import test from 'node:test';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { createKernelMemory } from '../src/notebook-kernel-memory.mjs';
import { launch, project } from './helpers.mjs';

async function open(t) {
  const p = project(t);
  const h = await launch(t, p, '../examples/notebook-extension', 'test/notebook-kernel-fixture');
  const path = join(p.root, 'kernel.gpnb');
  writeFileSync(path, JSON.stringify({ cells: [{ language: 'plaintext', text: 'Input' }] }));
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { id, kernel } } = await h.next('notebook');
  const send = op => h.send({ type: 'notebook', op, id, handle: 0 });
  send('focus');
  const state = async predicate => {
    for (;;) {
      const event = await h.next('notebookKernel');
      assert.equal(event.id, id);
      if (predicate(event.kernel)) return event.kernel;
    }
  };
  return { h, send, state, kernel };
}

test('discovery refreshes source actions and filters hidden controllers before selecting by command result', async t => {
  const { h, send, state, kernel } = await open(t);
  assert.equal(kernel.detecting, true);
  h.command('test.discoveryDone');
  await state(k => !k.detecting);
  send('selectKernel');
  const first = await h.next('pick');
  assert.deepEqual(first.items.map(i => i.label), ['Whole Notebook', 'Uppercase Text', 'Choose remote 0']);
  h.command('test.sourcesChanged');
  assert.equal((await h.next('dismissPick')).requestId, first.requestId);
  h.result(first, 2);
  const second = await h.next('pick');
  assert.equal(second.items[2].label, 'Choose remote 1');
  h.result(second, 2);
  assert.deepEqual(await h.message(), { connected: 1 });
  await state(k => k.label === 'Whole Notebook');
  h.command('test.removeSources');
  assert.deepEqual(await h.message(), { removed: true });
  send('selectKernel');
  const third = await h.next('pick');
  assert.deepEqual(third.items.map(i => i.label), ['Whole Notebook', 'Uppercase Text']);
  send('close');
  assert.equal((await h.next('dismissPick')).requestId, third.requestId);
  await h.stop();
});

test('preferred controller runs the entire notebook and can be interrupted and run again', async t => {
  const { h, send, state } = await open(t);
  for (let round = 0; round < 2; round++) {
    send('run');
    const pending = await state(k => k.busy);
    assert.equal(pending.started, false);
    assert.equal(pending.label, 'Whole Notebook');
    assert.equal(pending.interruptible, true);
    await state(k => k.started);
    if (!round) send('interrupt');
    else h.command('notebook.interruptExecution');
    await state(k => !k.busy && !k.started);
  }
  await h.stop();
});

test('controller selection and variable API, tree navigation, paging, refresh and disposal round-trip', async t => {
  const { h, send, state } = await open(t);
  h.command('test.chooseController');
  await state(k => k.variables);
  h.command('test.variables');
  assert.deepEqual(await h.message(), [{ variable: { name: 'rows', type: 'array', value: 'rows-0', expression: 'table.rows' },
    hasNamedChildren: true, indexedChildrenCount: 103 }]);
  send('variables');
  const first = await h.next('pick');
  assert.equal(first.items[0].detail, 'rows-0');
  h.command('test.variablesChanged');
  assert.equal((await h.next('dismissPick')).requestId, first.requestId);
  const next = await h.next('pick');
  assert.equal(next.items[0].detail, 'rows-1');
  h.result(next, 0);
  const page = await h.next('pick');
  assert.equal(page.items[1].label, 'length');
  assert.equal(page.items[2].label, 'rows[0]');
  assert.equal(page.items.at(-2).label, 'rows[99]');
  h.result(page, page.items.at(-1).handle);
  const last = await h.next('pick');
  assert.deepEqual(last.items.map(i => i.label), ['Back', 'rows[100]', 'rows[101]', 'rows[102]']);
  h.result(last, 0);
  const back = await h.next('pick');
  assert.equal(back.items.at(-2).label, 'rows[99]');
  h.command('test.disposeKernel');
  assert.equal((await h.next('dismissPick')).requestId, back.requestId);
  // The only kernel that is left has its name there, but nobody chose it.
  assert.equal((await state(k => !k.variables && !k.selected)).label, 'Uppercase Text');
  await h.stop();
});

test('cleared affinity asks again, implicit source context and interrupt without explicit end work', async t => {
  const { h, send, state } = await open(t);
  h.command('test.sourcesChanged');
  h.command('test.clearAffinity');
  assert.deepEqual(await h.message(), { reset: true });
  send('run');
  const picker = await h.next('pick');
  h.result(picker, picker.items.find(i => i.label === 'Choose local').handle);
  assert.deepEqual(await h.message(), { current: true });
  await state(k => k.started);
  h.command('test.cancelWithoutEnd');
  assert.deepEqual(await h.message(), { ready: true });
  send('interrupt');
  await state(k => !k.busy);
  send('run');
  await state(k => k.started);
  send('interrupt');
  await state(k => !k.busy);
  await h.stop();
});

test('the kernels that were used last are remembered, but not too many', t => {
  const file = join(project(t).dir, 'state', 'notebook-kernels.json');
  const fail = error => { throw error; };
  const book = (name, viewType = 'one') => ({ uri: { toString: () => 'file:///' + name }, viewType });
  const memory = createKernelMemory(file, fail);
  assert.equal(memory.of(book('a')), undefined);
  for (const id of ['k1', 'k2', 'k3', 'k4', 'k5', 'k6', 'k2']) memory.use(book('a'), id);
  memory.use(book('b'), 'k1');
  memory.use(book('a', 'two'), 'x');
  const again = createKernelMemory(file, fail);
  assert.deepEqual([again.of(book('a')), again.of(book('b')), again.of(book('a', 'two'))], ['k2', 'k1', 'x']);
  assert.deepEqual(again.recent('one'), ['k1', 'k2', 'k6', 'k5', 'k4']);
  assert.deepEqual(again.recent('two'), ['x']);
  again.forget(book('b'));
  again.clear();
  const last = createKernelMemory(file, fail);
  assert.deepEqual([last.of(book('a')), last.of(book('b')), last.recent('one')], ['k2', undefined, []]);
  const many = { books: Object.fromEntries(Array.from({ length: 1000 }, (_, index) => ['one file:///n' + index, 'k'])) };
  writeFileSync(file, JSON.stringify(many));
  const full = createKernelMemory(file, fail);
  full.use(book('a'), 'k');
  assert.deepEqual([full.of(book('a')), full.of(book('n0')), full.of(book('n1'))], ['k', undefined, 'k']);
  writeFileSync(file, '{"books": [');
  assert.deepEqual(createKernelMemory(file, fail).recent('one'), []);
});

test('a notebook gets its kernel back when it opens again, and the list shows it first', async t => {
  const p = project(t);
  const start = () => launch(t, p, '../examples/notebook-extension', 'test/notebook-kernel-fixture');
  const path = join(p.root, 'kernel.gpnb');
  writeFileSync(path, JSON.stringify({ cells: [{ language: 'plaintext', text: 'Input' }] }));
  const open = async h => {
    h.send({ type: 'notebook', op: 'open', path });
    const { event } = await h.next('notebook');
    h.send({ type: 'notebook', op: 'focus', id: event.id });
    return event;
  };
  const pick = async (h, id) => {
    h.send({ type: 'notebook', op: 'selectKernel', id });
    return h.next('pick');
  };
  const kernel = async (h, wanted) => {
    for (;;) {
      const { kernel } = await h.next('notebookKernel');
      if (wanted(kernel)) return kernel;
    }
  };
  let h = await start();
  let book = await open(h);
  h.command('test.discoveryDone');
  // The preferred kernel is not named while there are others.
  const found = await kernel(h, kernel => !kernel.detecting);
  assert.deepEqual([found.label, found.selected], [undefined, false]);
  const picker = await pick(h, book.id);
  h.result(picker, picker.items.find(item => item.label === 'Uppercase Text').handle);
  await kernel(h, kernel => kernel.selected && kernel.label === 'Uppercase Text');
  await h.stop();

  h = await start();
  book = await open(h);
  if (!book.kernel.selected) await kernel(h, kernel => kernel.selected && kernel.label === 'Uppercase Text');
  const [first, second] = (await pick(h, book.id)).items;
  assert.deepEqual([first.label, second.label], ['Uppercase Text', 'Whole Notebook']);
  assert.match(first.description, / - Currently Selected$/);
  await h.stop();
});
