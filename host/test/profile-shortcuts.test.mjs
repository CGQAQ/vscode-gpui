import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const platform = { darwin: 1, linux: 2, win32: 3 }[process.platform];
const other = platform === 1 ? 3 : 1;

async function start(t, { settings = '{"editor.tabSize":6}', shortcuts, env } = {}) {
  const p = project(t);
  const state = join(p.dir, 'state');
  mkdirSync(state);
  const paths = {
    settings: join(state, 'settings.json'), shortcuts: join(state, 'keybindings.json'),
    profile: join(p.dir, 'saved.code-profile'),
  };
  writeFileSync(paths.settings, settings);
  if (shortcuts !== undefined) writeFileSync(paths.shortcuts, shortcuts);
  return { h: await launch(t, { ...p, env }), paths };
}

async function choose(h, paths, importing) {
  h.command('workbench.profiles.actions.' + (importing ? 'importProfile' : 'exportProfile'));
  h.result(await h.next('pick'), 0);
  h.result(await h.next('fileDialog'), importing ? [paths.profile] : paths.profile);
  if (!importing) h.result(await h.next('profileExtensions'), []);
}

async function review(h, replies) {
  const request = await h.next('reviewShortcuts');
  h.result(request, replies);
  return request.rules;
}

function saveProfile(paths, keybindings, extra = {}, system = platform) {
  writeFileSync(paths.profile, JSON.stringify({
    name: 'Saved', keybindings: JSON.stringify({ keybindings, platform: system }), ...extra,
  }));
}
const settings = value => ({ settings: JSON.stringify({ settings: JSON.stringify(value) }) });

test('export offers only complete, supported shortcuts and never a free-form argument', async t => {
  const { h, paths } = await start(t, { shortcuts: `\uFEFF[
    // Mine
    { "key": "CTRL+K  ctrl+j", "command": "demo.first", "when": "editorTextFocus", "note": "private-note" },
    { "key": "ctrl+k ctrl+j", "command": "demo.first", "when": "editorTextFocus" },
    { "key": "ctrl+alt+9", "command": "cursorMove", "args": { "by": "wrappedLine", "to": "down", "value": 3, "select": true } },
    { "key": "ctrl+s", "command": "-workbench.action.files.save" },
    { "key": "ctrl+alt+1", "command": "workbench.action.terminal.sendSequence", "args": { "text": "private-token" } },
    { "key": "ctrl+alt+2", "command": "cursorMove", "args": { "to": "down", "secret": "private-token" } },
    { "key": "ctrl+[KeyB]", "command": "demo.scan" },
    { "key": "ctrl+alt+3", "command": "demo.unsupported", "when": "vim.active" },
    { "key": "ctrl+alt+4", "command": "private token" },
    null,
  ]` });
  await choose(h, paths);
  assert.deepEqual(await review(h, ['', '', 'Overlaps Save (ctrl+s)', '', null]), [
    { key: 'ctrl+k ctrl+j', command: 'demo.first', when: 'editorTextFocus' },
    { key: 'ctrl+alt+9', command: 'cursorMove', args: { to: 'down', by: 'wrappedLine', value: 3, select: true } },
    { key: 'ctrl+s', command: '-workbench.action.files.save' },
    { key: 'ctrl+[keyb]', command: 'demo.scan' },
    { key: 'ctrl+alt+3', command: 'demo.unsupported', when: 'vim.active' },
  ]);
  const picker = await h.next('pick');
  assert.equal(picker.placeholder, 'Select individual preferences to export. 5 shortcuts are left out.');
  assert.ok(picker.items.every(item => !item.picked));
  assert.deepEqual(picker.items.map(({ label, description }) => [label, description]), [
    ['editor.tabSize', '6'],
    ['Shortcut ctrl+k ctrl+j', 'demo.first when editorTextFocus'],
    ['Shortcut ctrl+alt+9', 'cursorMove {"to":"down","by":"wrappedLine","value":3,"select":true}'],
    ['Shortcut ctrl+s', 'remove workbench.action.files.save'],
    ['Shortcut ctrl+[keyb]', 'demo.scan'],
  ]);
  h.result(picker, [1, 3]);
  const modal = await h.next('modalMessage');
  assert.equal(modal.detail.trim(), 'Shortcut ctrl+k ctrl+j = demo.first when editorTextFocus\n' +
    'Shortcut ctrl+s = remove workbench.action.files.save');
  h.result(modal, modal.buttons[0].handle);
  assert.match((await h.next('message')).text, /exported/);
  const text = readFileSync(paths.profile, 'utf8');
  assert.doesNotMatch(text, /private/);
  const profile = JSON.parse(text);
  assert.deepEqual(Object.keys(profile), ['name', 'keybindings']);
  const resource = JSON.parse(profile.keybindings);
  assert.equal(resource.platform, platform);
  assert.deepEqual(JSON.parse(resource.keybindings), [
    { key: 'ctrl+k ctrl+j', command: 'demo.first', when: 'editorTextFocus' },
    { key: 'ctrl+s', command: '-workbench.action.files.save' },
  ]);
  await h.stop();
});

test('import appends reviewed shortcuts, keeps comments beside their entries and offers nothing twice', async t => {
  const original = '\uFEFF[\r\n    // lead, comment\r\n    { "key": "ctrl+j", "command": "mine",\r\n' +
    '      "args": { "text": "keep" } } // about mine, not theirs\r\n]\r\n';
  const { h, paths } = await start(t, { shortcuts: original });
  saveProfile(paths, `[
    // From another profile
    { "key": "ctrl+j", "command": "theirs" }, { "key": "ctrl+alt+j", "command": "second", "when": "editorTextFocus" },
    { "key": "ctrl+l", "command": "skipped", "args": "private" },
  ]`, settings({ 'editor.tabSize': 2 }));
  await choose(h, paths, true);
  await review(h, ['Overlaps Mine\u202e\n (ctrl+j)', '']);
  const picker = await h.next('pick');
  assert.match(picker.placeholder, /import\. 1 shortcut is left out\.$/);
  assert.deepEqual(picker.items.map(item => item.description),
    ['6 → 2', 'theirs. Overlaps Mine (ctrl+j)', 'second when editorTextFocus']);
  h.result(picker, [0, 1, 2]);
  const modal = await h.next('modalMessage');
  assert.match(modal.detail, /Shortcut ctrl\+j = theirs\. Overlaps Mine \(ctrl\+j\)\n/);
  assert.equal(readFileSync(paths.shortcuts, 'utf8'), original);
  h.result(modal, modal.buttons[0].handle);
  assert.match((await h.next('message')).text, /imported/);
  assert.equal(readFileSync(paths.shortcuts, 'utf8'), original
    .replace('} } // about', '} }, // about')
    .replace(/\]\r\n$/, '    {"key":"ctrl+j","command":"theirs"},\r\n' +
      '    {"key":"ctrl+alt+j","command":"second","when":"editorTextFocus"}\r\n]\r\n'));
  assert.deepEqual(JSON.parse(readFileSync(paths.settings)), { 'editor.tabSize': 2 });
  await choose(h, paths, true);
  assert.equal((await h.next('message')).text, 'No eligible profile preferences to import. 1 shortcut is left out.');
  await h.stop();
});

test('a rule hidden by a later local binding is offered again, while profile order is respected', async t => {
  const { h, paths } = await start(t, { shortcuts: '[{"key":"ctrl+j","command":"a"},{"key":"ctrl+j","command":"b"},]' });
  saveProfile(paths, '[{"key":"ctrl+j","command":"a"},{"key":"ctrl+j","command":"b"}]');
  await choose(h, paths, true);
  assert.match((await h.next('message')).text, /No eligible/);
  saveProfile(paths, '[{"key":"ctrl+j","command":"b"},{"key":"ctrl+j","command":"a"}]');
  await choose(h, paths, true);
  assert.deepEqual(await review(h, ['']), [{ key: 'ctrl+j', command: 'a' }]);
  h.result(await h.next('pick'), [0]);
  const modal = await h.next('modalMessage');
  h.result(modal, modal.buttons[0].handle);
  await h.next('message');
  assert.deepEqual(JSON.parse(readFileSync(paths.shortcuts)).map(item => item.command), ['a', 'b', 'a']);
  await h.stop();
});

test('a first import creates keybindings.json and shortcuts from another system stay out', async t => {
  const { h, paths } = await start(t);
  const rules = '[{"key":"ctrl+j","command":"demo"}]';
  saveProfile(paths, rules, settings({ 'editor.tabSize': 2 }), other);
  await choose(h, paths, true);
  const picker = await h.next('pick');
  assert.deepEqual(picker.items.map(item => item.label), ['editor.tabSize']);
  assert.match(picker.placeholder, /another operating system/);
  h.result(picker, [], false);
  saveProfile(paths, rules);
  await choose(h, paths, true);
  await review(h, ['']);
  h.result(await h.next('pick'), [0]);
  const modal = await h.next('modalMessage');
  h.result(modal, modal.buttons[0].handle);
  assert.match((await h.next('message')).text, /imported/);
  assert.equal(readFileSync(paths.shortcuts, 'utf8'), '[\n    {"key":"ctrl+j","command":"demo"}\n]\n');
  await h.stop();
});

test('stale shortcuts leave settings untouched and a broken file does not block other preferences', async t => {
  const { h, paths } = await start(t, { shortcuts: '[]' });
  saveProfile(paths, '[{"key":"ctrl+j","command":"demo"}]', settings({ 'editor.tabSize': 2 }));
  await choose(h, paths, true);
  await review(h, ['']);
  h.result(await h.next('pick'), [0, 1]);
  const modal = await h.next('modalMessage');
  writeFileSync(paths.shortcuts, '[ // newer\n]');
  h.result(modal, modal.buttons[0].handle);
  assert.match((await h.next('error')).text, /Could not import/);
  assert.equal(readFileSync(paths.shortcuts, 'utf8'), '[ // newer\n]');
  assert.equal(readFileSync(paths.settings, 'utf8'), '{"editor.tabSize":6}');
  writeFileSync(paths.shortcuts, '[{"private": ');
  for (const importing of [true, false]) {
    await choose(h, paths, importing);
    const picker = await h.next('pick');
    assert.deepEqual(picker.items.map(item => item.label), ['editor.tabSize']);
    assert.match(picker.placeholder, /Check keybindings\.json/);
    h.result(picker, [], false);
  }
  await h.stop();
});

test('malformed resources and an unusable workbench reply never reach the picker', async t => {
  const { h, paths } = await start(t);
  for (const [keybindings, system] of [['{"private":1}', platform], ['[{"private":', platform], [7, platform]]) {
    saveProfile(paths, keybindings, settings({ 'editor.tabSize': 2 }), system);
    await choose(h, paths, true);
    const { text } = await h.next('error');
    assert.match(text, /Could not import/);
    assert.doesNotMatch(text, /private/);
  }
  saveProfile(paths, '[{"key":"ctrl+j","command":"demo"}]');
  for (const [value, ok] of [[null, false], [[], true], [[7], true]]) {
    await choose(h, paths, true);
    h.result(await h.next('reviewShortcuts'), value, ok);
    assert.match((await h.next('error')).text, /Could not import/);
  }
  assert.ok(!h.pendingTypes().includes('modalMessage'));
  await h.stop();
});
