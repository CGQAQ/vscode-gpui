import assert from 'node:assert/strict';
import { resolve, sep } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

async function start(t) {
  return launch(t, project(t), resolve('test/quick-input-fixture'));
}

function event(h, pick, action, data) {
  h.send({ type: 'quickInput', ...pick.options.live, action, ...data });
}

test('showInputBox checks the first text at once and later ones after a pause', async t => {
  const h = await start(t);
  h.command('quick.testInput');
  const pick = await h.next('pick');
  assert.equal(pick.initialValue, '🌍old');
  assert.equal(pick.title, 'Create a branch');
  assert.equal(pick.placeholder, 'Name');
  assert.deepEqual(pick.options.note.nodes, [{ parts: [{ text: 'Choose a short name.' }] }]);
  assert.deepEqual(pick.options.selection, [2, 5]);
  assert.equal(pick.options.ignoreFocusOut, true);
  const type = value => event(h, pick, 'value', { value });
  const shown = async () => (await h.next('pick')).options.validation;
  // The answer for an older text comes too late.
  type('slow');
  await new Promise(resolve => setTimeout(resolve, 120));
  type('');
  assert.deepEqual(await shown(), { message: 'Required', severity: 3 });
  event(h, pick, 'accept');
  assert.deepEqual(await shown(), { message: 'Required', severity: 3 });
  type('throw');
  assert.deepEqual(await shown(), { message: 'Unable to validate this input.', severity: 3 });
  type('warn');
  event(h, pick, 'accept');
  assert.equal((await h.next('closeQuickInput')).session, pick.options.live.session);
  // Only mistakes keep it open. The first text and four others were checked.
  assert.deepEqual(await h.message(), ['warn', 5]);
  await h.stop();
});

test('a canceled prompt closes, and the next one starts anew', async t => {
  const h = await start(t);
  h.command('quick.testInput');
  const first = await h.next('pick');
  h.command('quick.cancel');
  assert.equal((await h.next('closeQuickInput')).session, first.options.live.session);
  assert.deepEqual(await h.message(), [null, 1]);
  h.command('quick.testInput');
  const second = await h.next('pick');
  event(h, first, 'accept');
  event(h, second, 'value', { value: 'valid' });
  event(h, second, 'accept');
  assert.deepEqual(await h.message(), ['valid', 2]);
  h.command('quick.testMasked');
  const secret = await h.next('pick');
  assert.equal(secret.options.password, true);
  event(h, secret, 'accept');
  assert.equal(await h.message(), 'received 11');
  assert.doesNotMatch(await h.stop(), /masked-test/);
});

test('showQuickPick opens before its rows are there, and a token closes it in every state', async t => {
  const h = await start(t);
  h.command('quick.testLate');
  const empty = await h.next('pick');
  assert.deepEqual([empty.items, empty.options.busy, empty.canPickMany], [[], true, true]);
  h.command('quick.late');
  const full = await h.next('pick');
  assert.equal(full.options.live.opening, false);
  assert.equal(full.options.live.fresh, true);
  assert.equal(full.options.busy, false);
  const checked = await h.next('pick');
  assert.equal(checked.options.live.fresh, false);
  assert.deepEqual(checked.options.selectedRows, [1]);
  event(h, checked, 'accept');
  assert.deepEqual(await h.message(), ['B']);
  for (const late of [false, true]) {
    h.command('quick.testLate');
    await h.next('pick');
    if (late) h.command('quick.late');
    if (late) await h.next('pick');
    h.command('quick.cancel');
    assert.equal(await h.message(), null);
  }
  await h.stop();
});

test('live picks preserve original buttons and reject stale handles after replacement', async t => {
  const h = await start(t);
  h.command('quick.testLivePick');
  const first = await h.next('pick');
  assert.equal(first.title, 'Pick a project (1/2)');
  assert.equal(first.options.live.opening, true);
  assert.deepEqual(first.options.activeRows, [2]);
  assert.deepEqual(first.options.selectedRows, [0]);
  assert.equal(first.options.matchDetail, true);
  assert.deepEqual(first.items.map(item => item.handle), [0, 2, 3]);
  assert.deepEqual(first.items.map(item => item.group), [undefined, 'More', 'More']);
  assert.equal(first.items[1].buttons[0].tooltip, 'Remove');
  assert.equal(first.items[1].buttons[0].look.glyph.id, 'trash');
  assert.equal(first.items[2].alwaysShow, true);
  assert.deepEqual(first.items.map(item => [item.tooltip, item.asks]), [['The first letter', undefined], [undefined, undefined], [undefined, true]]);
  event(h, first, 'button', { handle: -1 });
  assert.equal(await h.message(), 'back');
  event(h, first, 'button', { item: 2, handle: 0 });
  assert.deepEqual(await h.message(), [true, 'Beta', true]);
  event(h, first, 'active', { value: [1] });
  event(h, first, 'active', { value: [0] });
  assert.deepEqual(await h.message(), ['active', 'Alpha']);
  event(h, first, 'button', { handle: 1 });
  // The new rows come before those that the extension makes active.
  const next = await h.next('pick');
  assert.equal(next.options.live.session, first.options.live.session);
  assert.ok(next.options.live.revision > first.options.live.revision);
  assert.deepEqual([next.options.live.opening, next.options.live.fresh], [false, true]);
  assert.equal(next.options.activeRows, undefined);
  assert.equal(next.initialValue, undefined);
  const chosen = await h.next('pick');
  assert.equal(chosen.options.live.fresh, false);
  assert.deepEqual([chosen.options.activeRows, chosen.options.selectedRows], [[2], [2]]);
  event(h, first, 'button', { item: 2, handle: 0 });
  event(h, first, 'accept');
  event(h, next, 'button', { item: 2, handle: 0 });
  assert.deepEqual(await h.message(), [false, 'Gamma', true]);
  event(h, next, 'selection', { value: [0, 2] });
  event(h, next, 'accept');
  assert.deepEqual(await h.message(), ['selected', 'Alpha', 'Gamma']);
  assert.equal(await h.message(), 'accepted Alpha,Gamma');
  assert.equal((await h.next('closeQuickInput')).session, next.options.live.session);
  assert.equal(await h.message(), 'picker hidden');
  await h.stop();
});

test('icons, names of files and buttons in other places reach the window', async t => {
  const h = await start(t);
  h.command('quick.testLooks');
  const { items, options, title } = await h.next('pick');
  assert.equal(title, '2');
  const glyph = id => row => assert.equal(row.look.glyph.id, id);
  assert.deepEqual(items.map(item => [item.label, item.description]), [
    ['Sync all', 'now'], ['test.js', ''], ['Named', 'test.js'], ['deep', 'a' + sep + 'very'], ['Picture', undefined],
  ]);
  glyph('sync')(items[0]);
  assert.equal(items[0].look.glyph.spin, true);
  assert.equal(items[0].look.glyph.color, 'charts.red');
  const [label, description] = items[0].icons;
  assert.deepEqual(label.map(({ at, iconId, gap }) => [at, iconId, gap]), [[0, 'cloud', true], [5, 'arrow-right', undefined]]);
  assert.deepEqual(description.map(({ at, spin }) => [at, spin]), [[0, true]]);
  assert.match(items[1].look.file, /test\.js$/);
  assert.match(items[3].look.folder, /deep$/);
  assert.equal(items[4].look.picture.length, 2);
  assert.match(items[4].look.picture[1], /dark\.svg$/);
  assert.deepEqual(options.buttons.map(({ place, checked }) => [place, checked]), [
    [undefined, undefined], ['inline', undefined], ['input', true],
  ]);
  assert.equal(options.keepScroll, true);
  const { nodes } = options.note;
  assert.deepEqual(nodes[0].parts.map(part => part.iconId ?? part.text), ['See ', 'book', ' the ']);
  assert.deepEqual([nodes[1].href, nodes[1].title], ['command:quick.cancel', "Click to execute command 'quick.cancel'"]);
  await h.stop();
});

test('a value that the extension sets is reported by lists, after the active rows', async t => {
  const h = await start(t);
  h.command('quick.testValue');
  assert.deepEqual(await h.message(), ['value', 'a']);
  const pick = await h.next('pick');
  event(h, pick, 'active', { value: [0] });
  const set = await h.next('pick');
  assert.equal(set.initialValue, 'b');
  event(h, set, 'active', { value: [] });
  event(h, set, 'value', { value: 'b' });
  assert.deepEqual(await h.message(), ['active', 'A']);
  assert.deepEqual(await h.message(), ['active']);
  assert.deepEqual(await h.message(), ['value', 'b']);
  await h.stop();
});

test('a message settles when it is closed', async t => {
  const h = await start(t);
  h.command('quick.testMessage');
  const told = await h.next('message');
  assert.equal(told.text, 'Read this');
  await new Promise(resolve => setTimeout(resolve, 100));
  assert.ok(!h.pendingTypes().includes('message'));
  h.result(told, null, false);
  assert.equal(await h.message(), 'closed');
  await h.stop();
});

test('messages without a text show nothing, and a row without a label is empty', async t => {
  const h = await start(t);
  h.command('quick.testUnnamed');
  const dialog = await h.next('modalMessage');
  assert.deepEqual([dialog.text, dialog.detail], ['', 'Only this']);
  h.result(dialog, undefined, false);
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(({ label, description }) => [label, description]), [['', 'first'], ['Named', undefined]]);
  assert.ok(!h.pendingTypes().includes('message'));
  h.result(pick, 0);
  // The four before it would have come first.
  assert.equal((await h.next('message')).text, 'first');
  await h.stop();
});

test('createInputBox supports correction, multiple steps and new sessions on reshow', async t => {
  const h = await start(t);
  h.command('quick.testLiveBox');
  const first = await h.next('pick');
  assert.equal(first.options.validation.severity, 3);
  assert.deepEqual(first.options.selection, [0, 3]);
  event(h, first, 'value', { value: 'x' });
  const valid = await h.next('pick');
  assert.equal(valid.options.validation, undefined);
  assert.equal(valid.initialValue, undefined);
  event(h, valid, 'accept');
  assert.equal(await h.message(), 'submitted x');
  const step = await h.next('pick');
  assert.equal(step.initialValue, 'next');
  assert.deepEqual(step.options.selection, [2, 4]);
  event(h, step, 'accept');
  assert.equal(await h.message(), 'submitted next');
  assert.equal((await h.next('closeQuickInput')).session, first.options.live.session);
  assert.equal(await h.message(), 'box hidden');
  const again = await h.next('pick');
  assert.notEqual(again.options.live.session, first.options.live.session);
  event(h, first, 'accept');
  event(h, again, 'hide');
  assert.equal(await h.message(), 'box hidden');
  await h.stop();
});

test('showQuickPick reports each row that becomes active', async t => {
  const h = await start(t);
  h.command('quick.testPreview');
  const pick = await h.next('pick');
  for (const value of [[0], [], [5], [1]]) event(h, pick, 'active', { value });
  assert.deepEqual(await h.message(), ['preview', 0]);
  assert.deepEqual(await h.message(), ['preview', 1]);
  // Enter does nothing without a row.
  event(h, pick, 'active', { value: [] });
  event(h, pick, 'accept');
  event(h, pick, 'active', { value: [1] });
  event(h, pick, 'accept');
  assert.deepEqual(await h.message(), ['preview', 1]);
  assert.deepEqual(await h.message(), ['picked', 1]);
  await h.stop();
});

test('dialogs in the file system of an extension use a list', async t => {
  const h = await start(t);
  const dialog = (...args) => h.send({ type: 'command', id: 'quick.testDialog', args });
  const settled = async wanted => {
    for (;;) {
      const pick = await h.next('pick');
      if (!pick.options.busy && wanted(pick)) return pick;
    }
  };
  const names = pick => pick.items.map(item => item.label);
  dialog('open', { filters: { Text: ['txt'], Code: ['js'] }, title: 'Load' });
  const top = await settled(pick => pick.initialValue === '/top/');
  assert.equal(top.title, 'Load');
  assert.equal(top.options.matchLabel, false);
  assert.deepEqual(names(top), ['..', 'inner', 'a.js', 'b.txt']);
  // Typing goes into folders and finds names there.
  event(h, top, 'value', { value: '/top/inner/' });
  const inner = await settled(pick => names(pick).includes('note.txt'));
  event(h, inner, 'value', { value: '/top/b' });
  const back = await settled(pick => pick.options.activeRows?.length === 1);
  assert.equal(names(back)[back.options.activeRows[0]], 'b.txt');
  event(h, back, 'value', { value: '/top/inner/NO' });
  const found = await settled(pick => names(pick).includes('note.txt') && pick.options.activeRows?.length === 1);
  assert.deepEqual(found.options.activeRows, [names(found).indexOf('note.txt')]);
  event(h, found, 'accept');
  assert.deepEqual(await h.message(), ['quickfs:/top/inner/note.txt']);

  dialog('save', { defaultUri: 'quickfs:/top/new', filters: { Text: ['txt'] } });
  const save = await settled(pick => pick.initialValue === '/top/new');
  assert.deepEqual(save.options.selection, [5, 8]);
  event(h, save, 'accept');
  assert.equal(await h.message(), 'quickfs:/top/new.txt');
  dialog('save', { defaultUri: 'quickfs:/top/b.txt' });
  event(h, await settled(pick => pick.initialValue === '/top/b.txt'), 'accept');
  const question = await h.next('modalMessage');
  assert.match(question.text, /^b\.txt already exists/);
  h.result(question, 0);
  assert.equal(await h.message(), 'quickfs:/top/b.txt');

  dialog('open', { defaultUri: 'untitled:Draft' });
  assert.match((await h.next('message')).text, /^File system provider for untitled:Draft is not available/);
  assert.equal(await h.message(), null);
  await h.stop();
});
