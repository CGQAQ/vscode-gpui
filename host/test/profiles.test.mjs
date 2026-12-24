import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const fixture = 'test/profiles-fixture';
const exportProfile = 'workbench.profiles.actions.exportProfile';
const importProfile = 'workbench.profiles.actions.importProfile';

async function start(t, env) {
  const p = project(t);
  const user = join(p.dir, 'state', 'settings.json');
  mkdirSync(join(p.dir, 'state'));
  writeFileSync(user, '\uFEFF{\r\n // preserve\r\n "editor.tabSize": 2, "editor.insertSpaces": true,\r\n "auth.token": "private" ,\r\n}\r\n');
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), '{"editor.lineHeight": 34}');
  const h = await launch(t, { ...p, env }, fixture);
  return { h, p, user };
}

// The workbench knows no extensions of the user here.
const none = async h => h.result(await h.next('profileExtensions'), []);

async function provider(h, command) {
  h.command(command);
  const picker = await h.next('pick');
  assert.deepEqual(picker.items.map(item => item.label), ['Local File', 'Test Profiles']);
  assert.equal(picker.items[1].description, 'test.profiles / fixture');
  h.result(picker, picker.items[1].handle);
  if (command !== importProfile) await none(h);
}

async function read(h, id) {
  await provider(h, importProfile);
  h.result(await h.next('pick'), id);
  const modal = await h.next('modalMessage');
  assert.equal(modal.buttons[0].label, 'Read Profile');
  assert.match(modal.text, /test.profiles/);
  h.result(modal, modal.buttons[0].handle);
}

async function choose(h, labels) {
  const picker = await h.next('pick');
  assert.equal(picker.canPickMany, true);
  assert.ok(picker.items.every(item => !item.picked));
  assert.deepEqual(picker.items.map(i => i.label).sort(), ['editor.insertSpaces', 'editor.tabSize',
    'test.profiles / count', 'test.profiles / theme']);
  const handles = picker.items.filter(i => labels.includes(i.label)).map(i => i.handle);
  h.result(picker, [...handles, 4096]);
  const modal = await h.next('modalMessage');
  assert.deepEqual(modal.detail.trim().split('\n').map(line => line.split(' = ')[0]).sort(), labels.sort());
  return modal;
}

test('provider export uses only approved preferences, even for extension-originated commands', async t => {
  const { h } = await start(t);
  for (const id of [importProfile, exportProfile]) assert.ok(h.ready.builtinCommands.some(c => c.id === id));
  const menus = await h.next('menus');
  assert.ok(menus.palette[importProfile] && menus.palette[exportProfile]);
  await provider(h, 'fixture.export');
  const modal = await choose(h, ['editor.tabSize', 'test.profiles / theme']);
  assert.match(modal.text, /test.profiles/);
  assert.match(modal.detail, /theme = "dark"/);
  assert.equal(modal.buttons[0].label, 'Export');
  h.result(modal, modal.buttons[0].handle);
  const { name, content } = await h.message();
  assert.equal(name, 'Default');
  assert.deepEqual(JSON.parse(content), {
    name, settings: JSON.stringify({ settings: '{"editor.tabSize":2}' }),
    globalState: JSON.stringify({ storage: { 'test.profiles': '{"theme":"dark"}' } }),
  });
  assert.match((await h.next('message')).text, /exported/);
  assert.ok(!h.pendingTypes().includes('openExternal'));
  await h.stop();
});

test('import receives a URI, previews exact changes and refreshes live mementos and JSONC settings', async t => {
  const { h, user, p } = await start(t);
  await read(h, 'demo://profiles/example');
  assert.deepEqual(await h.message(), { ref: 'demo://profiles/example', uri: true });
  const modal = await choose(h, ['editor.tabSize', 'test.profiles / count']);
  assert.equal(modal.buttons[0].label, 'Import');
  assert.match(modal.detail, /editor.tabSize = 2 → 8/);
  assert.match(modal.detail, /count = 3 → 9/);
  h.result(modal, modal.buttons[0].handle);
  assert.match((await h.next('message')).text, /imported/);
  const text = readFileSync(user, 'utf8');
  assert.ok(text.startsWith('\uFEFF{\r\n'));
  assert.match(text, /\/\/ preserve/);
  assert.match(text, /"auth.token": "private"/);
  assert.match(text, /"editor.insertSpaces": true/);
  const expected = { count: 9, theme: 'dark', unregistered: true, flag: true, tabSize: 8 };
  h.command('fixture.values');
  assert.deepEqual(await h.message(), expected);
  await h.stop();
  const again = await launch(t, p, fixture);
  await provider(again, exportProfile);
  const picker = await again.next('pick');
  assert.equal(picker.items.find(i => i.label.endsWith('/ count')).description, '9');
  again.result(picker, [], false);
  again.command('fixture.values');
  assert.deepEqual(await again.message(), expected);
  await again.stop();
});

test('selection and final consent are independent, with no import, export or read on refusal', async t => {
  const { h, user } = await start(t);
  const original = readFileSync(user);
  await provider(h, importProfile);
  h.result(await h.next('pick'), 'private');
  h.result(await h.next('modalMessage'), null, false);
  await provider(h, exportProfile);
  h.result(await h.next('pick'), []);
  await provider(h, exportProfile);
  h.result(await choose(h, ['test.profiles / theme']), null, false);
  await read(h, 'code-gpui://profile/fixture/short-id');
  assert.deepEqual(await h.message(), { ref: 'short-id', uri: false });
  h.result(await choose(h, ['editor.tabSize', 'test.profiles / theme']), null, false);
  h.command('fixture.values');
  assert.deepEqual(await h.message(), { count: 3, theme: 'dark', unregistered: true, flag: true, tabSize: 2 });
  assert.deepEqual(readFileSync(user), original);
  await h.stop();
});

test('cancel from progress and provider disposal signal both real Code OSS tokens', async t => {
  const { h } = await start(t, { TEST_PROFILE_DELAY: '1' });
  await read(h, 'wait');
  assert.equal(await h.message(), 'waiting');
  const progress = await h.next('progress');
  assert.equal(progress.cancellable, true);
  h.send({ type: 'cancelProgress', id: progress.id });
  assert.equal(await h.message(), 'canceled');
  assert.equal((await h.next('progress')).done, true);
  await provider(h, exportProfile);
  const modal = await choose(h, ['editor.tabSize']);
  h.result(modal, modal.buttons[0].handle);
  assert.equal(await h.message(), 'waiting');
  h.command('fixture.dispose');
  assert.deepEqual([await h.message(), await h.message()].sort(), ['canceled', 'disposed']);
  h.command(exportProfile);
  const picker = await h.next('pick');
  assert.deepEqual(picker.items.map(i => i.label), ['Local File']);
  h.result(picker, undefined, false);
  await h.stop();
});

test('unregister dismisses outstanding pickers and invalidates late replies', async t => {
  const { h } = await start(t);
  await provider(h, exportProfile);
  const stale = await h.next('pick');
  h.command('fixture.dispose');
  assert.equal((await h.next('dismissPick')).requestId, stale.requestId);
  assert.equal(await h.message(), 'disposed');
  h.result(stale, [0]);
  h.command('fixture.values');
  await h.message();
  assert.ok(!h.pendingTypes().includes('modalMessage'));
  await h.stop();
});

test('sync registration replacement invalidates an outstanding approval, including empty lists', async t => {
  const { h } = await start(t);
  await provider(h, exportProfile);
  const modal = await choose(h, ['test.profiles / count']);
  h.send({ type: 'command', id: 'fixture.keys', args: [[]] });
  assert.equal(await h.message(), 'changed');
  h.result(modal, modal.buttons[0].handle);
  assert.match((await h.next('error')).text, /Could not export/);
  await provider(h, exportProfile);
  const picker = await h.next('pick');
  assert.deepEqual(picker.items.map(i => i.label), ['editor.tabSize', 'editor.insertSpaces']);
  h.result(picker, [], false);
  await h.stop();
});

test('stale settings and malformed content leave both resources untouched without quoting private input', async t => {
  const { h, user } = await start(t);
  await read(h, 'malformed');
  assert.doesNotMatch((await h.next('error')).text, /sensitive-data/);
  await read(h, 'missing');
  await read(h, 'example');
  assert.deepEqual(await h.message(), { ref: 'example', uri: false });
  const modal = await choose(h, ['editor.tabSize', 'test.profiles / count']);
  const external = '{ "editor.tabSize": 4 }\n';
  writeFileSync(user, external);
  h.result(modal, modal.buttons[0].handle);
  assert.match((await h.next('error')).text, /Could not import/);
  h.command('fixture.values');
  assert.equal((await h.message()).count, 3);
  assert.equal(readFileSync(user, 'utf8'), external);
  await h.stop();
});

test('local .code-profile files round-trip via native file dialogs without a provider', async t => {
  const p = project(t);
  const user = join(p.dir, 'state', 'settings.json');
  const target = join(p.dir, 'saved.code-profile');
  mkdirSync(join(p.dir, 'state'));
  writeFileSync(user, '{"editor.tabSize":6,"password":"never"}');
  writeFileSync(target, 'unchanged');
  const h = await launch(t, p);
  h.command(exportProfile);
  h.result(await h.next('pick'), 0);
  const save = await h.next('fileDialog');
  assert.equal(save.operation, 'save');
  assert.deepEqual(save.filters, [['Profile', ['code-profile']]]);
  h.result(save, target);
  await none(h);
  const options = await h.next('pick');
  assert.deepEqual(options.items.map(i => i.label), ['editor.tabSize']);
  h.result(options, [0]);
  const review = await h.next('modalMessage');
  assert.ok(review.text.includes('saved.code-profile'));
  assert.equal(readFileSync(target, 'utf8'), 'unchanged');
  h.result(review, review.buttons[0].handle);
  assert.match((await h.next('message')).text, /exported/);
  const exported = JSON.parse(readFileSync(target));
  assert.deepEqual(exported, { name: 'Default', settings: JSON.stringify({ settings: '{"editor.tabSize":6}' }) });
  writeFileSync(user, '{"editor.tabSize":2,"password":"retain"}');
  h.command(importProfile);
  h.result(await h.next('pick'), 0);
  const open = await h.next('fileDialog');
  assert.equal(open.operation, 'open');
  h.result(open, [target]);
  h.result(await h.next('pick'), [0]);
  const confirm = await h.next('modalMessage');
  assert.match(confirm.detail, /2 → 6/);
  h.result(confirm, confirm.buttons[0].handle);
  assert.match((await h.next('message')).text, /imported/);
  assert.deepEqual(JSON.parse(readFileSync(user)), { 'editor.tabSize': 6, password: 'retain' });
  await h.stop();
});
