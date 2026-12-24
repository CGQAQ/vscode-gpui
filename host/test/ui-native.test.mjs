import assert from 'node:assert/strict';
import { existsSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { pathToFileURL } from 'node:url';
import { launch, project } from './helpers.mjs';

// Only the bundled host runs. All native interactions are simulated replies.
async function setup(t) {
  const info = project(t);
  const h = await launch(t, info, resolve('test/ui-native-fixture'));
  function run(name, ...args) { h.send({ type: 'command', id: 'uiTest.' + name, args }); }
  return { h, run, root: info.root, file: info.path };
}

test('quick picks preserve initial checks and original item identity through separators and cancellation', async t => {
  const { h, run } = await setup(t);
  run('pick');
  const first = await h.next('pick');
  assert.equal(first.canPickMany, true);
  assert.deepEqual(first.items, [
    { handle: 0, label: 'Alpha' },
    { handle: 2, label: 'Beta', group: 'Other' },
    { handle: 3, label: 'Alpha', description: 'Another', group: 'Other' },
  ]);
  assert.deepEqual(first.options.selectedRows, [0, 3]);
  h.result(first, [2, 3]);
  assert.deepEqual(await h.message(), [2, 3]);
  run('pick');
  h.result(await h.next('pick'), []);
  assert.deepEqual(await h.message(), []);
  run('pick');
  h.result(await h.next('pick'), null, false);
  assert.equal(await h.message(), 'pick dismissed');
  run('pick');
  const pending = await h.next('pick');
  run('cancelPick');
  for (let session; session !== pending.options.live.session;) ({ session } = await h.next('closeQuickInput'));
  assert.equal(await h.message(), 'pick dismissed');
  h.result(pending, [0]);
  run('pick', false);
  const single = await h.next('pick');
  assert.equal(single.canPickMany, false);
  h.result(single, 0);
  assert.equal(await h.message(), 0);
  await h.stop();
});

test('clipboard requests are individually authorized and denied contents stay private', async t => {
  const { h, run } = await setup(t);
  const text = 'mock clipboard line\n🧪';
  run('clipboard', 'write', text);
  const write = await h.next('clipboard');
  assert.equal(write.operation, 'write');
  assert.equal(write.text, text);
  h.result(write, null);
  assert.equal(await h.message(), null);

  run('clipboard', 'read');
  const read = await h.next('clipboard');
  assert.equal(read.operation, 'read');
  assert.equal(read.text, undefined);
  h.result(read, text);
  assert.equal(await h.message(), text);

  run('clipboard', 'read');
  const denied = await h.next('clipboard');
  assert.notEqual(denied.requestId, read.requestId);
  h.result(denied, 'never forward this denied value', false);
  assert.match((await h.message()).error, /read was not approved/);
  run('clipboard', 'write', text);
  h.result(await h.next('clipboard'), null, false);
  assert.match((await h.message()).error, /write was not approved/);
  const log = await h.stop();
  assert.doesNotMatch(log, /mock clipboard|never forward/);
});

test('open and save dialogs use local URIs, folder flags, multiple selection and exact destinations', async t => {
  const { h, run, root, file } = await setup(t);
  const other = join(root, 'program #2.D.TS');
  writeFileSync(other, 'text');
  const filters = { Scripts: ['js', 'd.ts'] };
  run('dialog', 'open', { defaultUri: pathToFileURL(root).href, title: 'Pick scripts',
    openLabel: 'Import', canSelectMany: true, canSelectFiles: true, canSelectFolders: true, filters });
  const open = await h.next('fileDialog');
  assert.deepEqual(open, {
    type: 'fileDialog', requestId: open.requestId, operation: 'open',
    files: true, directories: true, multiple: true, defaultPath: root, filters: [['Scripts', ['js', 'd.ts']]],
    title: 'Pick scripts', label: 'Import', types: ['js', 'd.ts'],
  });
  h.result(open, [file, other, root]);
  assert.deepEqual(await h.message(), [file, other, root]);

  const destination = join(root, 'New #1 📝.txt');
  run('dialog', 'save', { defaultUri: pathToFileURL(destination).href, saveLabel: 'Export', filters: { Text: ['txt'] } });
  const save = await h.next('fileDialog');
  assert.equal(save.operation, 'save');
  assert.equal(save.label, 'Export');
  assert.equal(save.defaultPath, destination);
  assert.deepEqual(save.filters, [['Text', ['txt']]]);
  h.result(save, destination);
  assert.equal(await h.message(), destination);
  assert.equal(existsSync(destination), false);
  await h.stop();
});

test('dialog cancellation, default options, folder-only selection and files of other types', async t => {
  const { h, run, root, file } = await setup(t);
  run('dialog', 'open');
  const defaults = await h.next('fileDialog');
  assert.equal(defaults.files, true);
  assert.equal(defaults.directories, false);
  assert.equal(defaults.multiple, false);
  h.result(defaults, null, false);
  assert.equal(await h.message(), null);

  run('dialog', 'save');
  h.result(await h.next('fileDialog'), null, false);
  assert.equal(await h.message(), null);

  run('dialog', 'open', { canSelectFolders: true });
  const folder = await h.next('fileDialog');
  assert.equal(folder.files, false);
  assert.equal(folder.directories, true);
  h.result(folder, [root]);
  assert.deepEqual(await h.message(), [root]);

  // The filters only help to find a file.
  run('dialog', 'open', { filters: { Text: ['txt'] } });
  h.result(await h.next('fileDialog'), [file]);
  assert.deepEqual(await h.message(), [file]);

  run('dialog', 'open', { filters: { All: ['*'] } });
  h.result(await h.next('fileDialog'), [file]);
  assert.deepEqual(await h.message(), [file]);

  await h.stop();
});

test('progress reports are cumulative and cancellation reaches the upstream token exactly once', async t => {
  const { h, run } = await setup(t);
  run('progress', 'wait');
  const start = await h.next('progress');
  assert.deepEqual(start, { type: 'progress', id: start.id, title: 'Indexing', message: '', cancellable: true, done: false,
    place: 'notification', source: { id: 'gpui.native-ui-test', label: 'Native UI test' } });
  assert.deepEqual(await h.next('progress'), { ...start, message: 'Preparing', percent: 12.5 });
  const waiting = await h.next('progress');
  assert.deepEqual(waiting, { ...start, message: 'Waiting', percent: 37.5 });
  h.send({ type: 'cancelProgress', id: start.id + 1 });
  h.send({ type: 'cancelProgress', id: start.id });
  h.send({ type: 'cancelProgress', id: start.id });
  assert.deepEqual(await h.next('progress'), { ...waiting, cancellable: false });
  assert.deepEqual(await h.next('progress'), { ...waiting, cancellable: false, done: true });
  assert.equal(await h.message(), 'cancelled');

  for (const mode of ['complete', 'fail']) {
    run('progress', mode);
    const first = await h.next('progress');
    assert.notEqual(first.id, start.id);
    assert.equal(first.cancellable, false);
    assert.equal(first.place, 'window');
    assert.equal((await h.next('progress')).message, 'Preparing');
    assert.equal((await h.next('progress')).done, true);
    assert.deepEqual(await h.message(), mode === 'complete' ? 'complete' : { error: 'Test interruption' });
  }
  await h.stop();
});

test('status items use the leading Codicon, preserve plain text and dispose icon-only entries', async t => {
  const { h, run } = await setup(t);
  let id;
  for (const [source, text, icon] of [
    ['  No icon  ', '  No icon  '],
    ['$(claude) Claude Code', 'Claude Code', '\uec82'],
    ['$(refresh~spin) Sync $(check)', 'Sync', '\ueb37'],
    ['Done $(check)', 'Done'],
    ['$(not-a-codicon) Ready', 'Ready'],
    ['$(not-a-codicon)', 'Test status'],
    ['$(check)', '', '\ueab2'],
  ]) {
    run('status', source);
    const status = await h.next('status');
    id ??= status.id;
    assert.equal(status.id, id);
    assert.equal(status.left, true);
    assert.equal(status.priority, 0);
    assert.equal(status.text, text, source);
    assert.equal(status.icon, icon, source);
    assert.equal(status.iconId, icon ? source.match(/\$\(([\w-]+)/)[1] : undefined, source);
    assert.equal(status.tooltip, 'Open status');
    assert.equal(status.command, 'uiTest.status');
  }
  run('status');
  assert.deepEqual(await h.next('status'), { type: 'status', id, text: '' });
  await h.stop();
});

test('status placement, theme colors, inline glyphs and revision-bound action arguments', async t => {
  const { h, run } = await setup(t);
  const click = ({ id, revision }) => h.send({ type: 'statusClick', id, revision });
  run('status', 'Left');
  const left = await h.next('status');
  run('statusAction', 'warning');
  const right = await h.next('status');
  assert.notEqual(left.id, right.id);
  assert.equal(right.left, false);
  assert.equal(right.priority, 101.25);
  assert.equal(right.secondary, left.secondary);
  assert.ok(Number.isInteger(right.secondary));
  // The window asks for text with links and icons when it shows it.
  assert.equal(right.asks, true);
  h.send({ type: 'tip', request: 3, of: 'status', id: right.id });
  assert.equal((await h.next('tip')).text.value, '**Click** warning');
  assert.deepEqual(right.color, { id: 'statusBarItem.warningForeground' });
  assert.equal(right.background, 'statusBarItem.warningBackground');
  assert.deepEqual(right.parts, [
    { text: 'A ' }, { icon: '\ueab2', iconId: 'check' },
    { text: ' B ' }, { icon: '\ueb37', iconId: 'refresh', spin: true },
    { text: '$(add) ' }, { icon: '\ueab2', iconId: 'check' },
  ]);
  assert.ok(!JSON.stringify(right).includes('status argument'));
  click(right);
  assert.deepEqual(await h.message(), [[true, 'warning', 42]]);

  run('statusAction', 'raw');
  const updated = await h.next('status');
  assert.equal(updated.id, right.id);
  assert.equal(updated.color, '#123abc');
  assert.equal(updated.background, undefined);
  assert.ok(updated.revision > right.revision);
  click(right);
  click(updated);
  assert.deepEqual(await h.message(), [[true, 'warning', 42], [true, 'raw', 42]]);

  run('statusAction');
  assert.deepEqual(await h.next('status'), { type: 'status', id: right.id, text: '' });
  click(updated);
  run('statusAction', 'custom');
  const restored = await h.next('status');
  assert.equal(restored.id, right.id);
  assert.deepEqual(restored.color, { id: 'editor.foreground' });
  assert.equal(restored.background, undefined);
  click(updated);
  click(restored);
  assert.deepEqual(await h.message(), [[true, 'warning', 42], [true, 'raw', 42], [true, 'custom', 42]]);
  await h.stop();
});

test('modal prompts preserve severity, detail, mnemonics, duplicate objects and the close affordance', async t => {
  const { h, run } = await setup(t);
  run('modal');
  const info = await h.next('modalMessage');
  assert.equal(info.level, 'info');
  assert.equal(info.text, 'Sync complete');
  assert.equal(info.detail, undefined);
  assert.deepEqual(info.buttons, []);
  h.result(info, null, false);
  const warning = await h.next('modalMessage');
  assert.equal(warning.level, 'warn');
  assert.equal(warning.text, 'Save changes?');
  assert.equal(warning.detail, 'Two copies remain.\nChoose one.');
  const label = process.platform === 'win32' ? '&Save && exit' : 'Save & exit';
  assert.deepEqual(warning.buttons, [
    { label: 'Stay', handle: 0, isCloseAffordance: true },
    { label, handle: 1, isCloseAffordance: false },
    { label, handle: 2, isCloseAffordance: false },
  ]);
  h.result(warning, 2);
  const failure = await h.next('modalMessage');
  assert.equal(failure.level, 'error');
  assert.equal(failure.buttons[0].isCloseAffordance, true);
  h.result(failure, null, false);
  assert.deepEqual(await h.message(), ['modal', true, 2, true]);
  await h.stop();
});

test('modal string actions return the original value and synthetic cancellation returns undefined', async t => {
  const { h, run } = await setup(t);
  for (const [value, ok, expected] of [[0, true, '&&Open'], [1, true, 'More(&&M)'], [0, false, null], [99, true, null]]) {
    run('modal', 'strings');
    const message = await h.next('modalMessage');
    assert.deepEqual(message.buttons.map(button => button.label),
      process.platform === 'win32' ? ['&Open', 'More(&M)'] : ['Open', 'More']);
    h.result(message, value, ok);
    assert.equal(await h.message(), expected);
  }
  await h.stop();
});

test('modal messages share the native dialog queue while nonmodal ones are messages with buttons', async t => {
  const { h, run } = await setup(t);
  run('modal', 'serial');
  const first = await h.next('modalMessage');
  assert.equal(first.text, 'First');
  run('modal', 'plain');
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(item => item.label), ['Continue', 'Stop']);
  assert.deepEqual(pick.notice, { level: 'warn', source: { id: 'gpui.native-ui-test', label: 'Native UI test' } });
  h.result(pick, 1);
  assert.equal(await h.message(), 'Stop');
  h.result(first, 0);
  const dialog = await h.next('fileDialog');
  assert.ok(dialog.requestId > pick.requestId);
  h.result(dialog, null, false);
  const third = await h.next('modalMessage');
  assert.equal(third.text, 'Third');
  h.result(third, 0);
  assert.deepEqual(await h.message(), ['Continue', null, 'Done']);
  await h.stop();
});
