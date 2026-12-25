import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { launch, project, testStates } from './helpers.mjs';

async function setup(t, settings = {}) {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify(settings));
  for (const name of ['math', 'text']) writeFileSync(join(p.root, name + '.test.js'), 'line\n'.repeat(9));
  const h = await launch(t, p, 'test/test-results-fixture');
  const send = (op, id, args) => h.send({ type: 'testing', op, id, args });
  const until = testStates(h);
  const labels = s => s.items.map(i => i.label);
  send('open');
  const tree = await until(s => labels(s).includes('Math'));
  const id = (...names) => ['results', ...names].join('\0');
  return { p, h, send, until, labels, tree, id };
}

const ran = run => run.tests.filter(test => test.states[0] !== 'unset').map(test => test.label).sort();

test('tests have an order, and can be a list', async t => {
  const { send, until, labels, tree, id, h } = await setup(t);
  assert.deepEqual([tree.list, tree.sorting, tree.hides], [false, 'location', false]);
  assert.deepEqual([tree.canRun, tree.canDebug, tree.canCover], [true, true, false]);
  assert.deepEqual(tree.items.map(({ hidden, other }) => [hidden, other]), Array(2).fill([false, false]));
  send('toggle', id('math'));
  send('toggle', id('text'));
  await until(s => s.items.length === 6);
  send('run');
  const { counts } = await until(s => !s.running && s.historySize === 1);
  assert.deepEqual(counts, { passed: 1, failed: 2, skipped: 1 });

  async function shows(names) { await until(s => labels(s).join() === names.join()); }
  send('sort', undefined, ['status']);
  await shows(['Math', 'divides numbers', 'adds numbers', 'Text', 'joins lines', 'trims lines']);
  send('sort', undefined, ['location']);
  await shows(['Math', 'adds numbers', 'divides numbers', 'Text', 'joins lines', 'trims lines']);
  send('show', undefined, ['list']);
  await shows(['adds numbers', 'divides numbers', 'joins lines', 'trims lines']);
  send('sort', undefined, ['duration']);
  const list = await until(s => labels(s)[0] === 'divides numbers');
  assert.deepEqual(list.items.map(({ label, description, depth, expandable }) => [label, description, depth, expandable]), [
    ['divides numbers', 'Math', 0, false], ['adds numbers', 'Math', 0, false],
    ['joins lines', 'Text', 0, false], ['trims lines', 'Text', 0, false]]);
  assert.deepEqual([list.list, list.sorting], [true, 'duration']);

  // The only controller has no row, so closing all leaves its groups.
  send('show', undefined, ['tree']);
  await until(s => s.items.length === 6);
  send('collapseAll');
  await shows(['Math', 'Text']);
  await h.stop();
});

test('a click on a row opens it and closes it again', async t => {
  const { send, until, labels, id, h } = await setup(t);
  // The window says with each click whether the rows inside open too.
  const click = all => send('toggle', id('math'), [{ all }]);
  click(false);
  await until(s => labels(s).join() === 'Math,adds numbers,divides numbers,Text');
  click(false);
  await until(s => labels(s).join() === 'Math,Text');
  click(true);
  await until(s => labels(s).join() === 'Math,adds numbers,divides numbers,Text');
  await h.stop();
});

test('hidden tests are neither shown nor run', async t => {
  const { send, until, labels, id, h } = await setup(t);
  send('hide', id('math', 'divides'));
  await until(s => s.hides);
  send('toggle', id('math'));
  const { items } = await until(s => labels(s).includes('adds numbers'));
  assert.equal(items.some(({ label }) => label === 'divides numbers'), false);
  send('run');
  const all = await until(s => !s.running && s.historySize === 1);
  assert.deepEqual(ran(all.run), ['adds numbers', 'joins lines', 'trims lines']);
  // One that somebody asks for runs.
  send('run', id('math', 'divides'));
  const one = await until(s => !s.running && s.historySize === 2);
  assert.deepEqual(ran(one.run), ['divides numbers']);

  send('filter', undefined, [{ text: '@hidden' }]);
  const shown = await until(s => labels(s).includes('divides numbers'));
  assert.deepEqual(shown.items.filter(({ hidden }) => hidden).map(({ label }) => label), ['divides numbers']);
  send('filter', undefined, [{ text: '' }]);
  await until(s => !labels(s).includes('divides numbers'));
  send('unhide', id('math', 'divides'));
  await until(s => !s.hides && labels(s).includes('divides numbers'));
  send('hide', id('text'));
  await until(s => !labels(s).includes('Text'));
  h.command('testing.unhideAllTests');
  await until(s => !s.hides && labels(s).includes('Text'));
  await h.stop();
});

/** A file with changes that nobody has saved. */
const changed = p => ({ type: 'document', path: join(p.root, 'math.test.js'), version: 1, languageId: 'javascript',
  text: 'changed\n', active: true, dirty: true });

test('the test that runs can be selected, or the closed group around it', async t => {
  const { p, h, send, until, id } = await setup(t, { 'testing.followRunningTest': true, 'testing.saveBeforeTest': false });
  h.send(changed(p));
  send('run', id('math', 'divides'));
  const around = await h.next('revealTest');
  assert.deepEqual([around.id, around.open, around.focus], [id('math'), false, false]);
  await until(s => !s.running && s.historySize === 1);
  assert.equal(h.pendingTypes().includes('saveRequest'), false);
  await h.stop();
});

test('files are saved before a run, and groups open for the test that runs', async t => {
  const { p, h, send, until, labels, id } = await setup(t, {
    'testing.followRunningTest': true, 'testing.alwaysRevealTestOnStateChange': true });
  h.send(changed(p));
  send('run', id('text', 'trims'));
  const save = await h.next('saveRequest');
  assert.equal(save.path, changed(p).path);
  assert.equal(h.pendingTypes().includes('revealTest'), false);
  h.send({ type: 'save', path: save.path });
  h.result(save);
  assert.equal((await h.next('revealTest')).id, id('text', 'trims'));
  await until(s => labels(s).includes('trims lines') && !s.running && s.historySize === 1);
  await h.stop();
});
