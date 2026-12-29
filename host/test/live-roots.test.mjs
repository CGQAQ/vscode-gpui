import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { setTimeout as delay } from 'node:timers/promises';
import { launch, project } from './helpers.mjs';

const settings = root => join(root, '.vscode', 'settings.json');
const indexed = roots => roots.map((root, index) => ({ ...root, index }));

async function start(t, saved = false) {
  const p = project(t);
  const extra = join(p.dir, 'extra');
  const first = { path: p.root, name: 'project' }, second = { path: extra, name: 'Extra' };
  for (const [index, folder] of [first, second].entries()) {
    mkdirSync(join(folder.path, '.vscode'), { recursive: true });
    writeFileSync(settings(folder.path), JSON.stringify({ 'roots.value': index + 1 }));
    writeFileSync(join(folder.path, '.vscode', 'tasks.json'), JSON.stringify({
      version: '2.0.0', tasks: [{ label: 'Build', type: 'process', command: process.execPath }],
    }));
  }
  writeFileSync(join(extra, 'extra.js'), '');
  const file = join(p.dir, 'Team.code-workspace');
  if (saved) {
    writeFileSync(file, '{"folders":[],"settings":{"roots.value":3}}');
    p.env = { CODE_GPUI_WORKSPACE_FILE: file };
  }
  const h = await launch(t, p, 'test/live-roots-fixture');
  const run = (name, ...args) => h.send({ type: 'command', id: 'fixture.roots.' + name, args });
  async function line() { return JSON.parse((await h.next('channelAppend')).text); }
  async function status() { run('status', p.root, extra, file); return h.message(); }
  async function change(revision, folders, added = [], removed = [], request) {
    h.send({ type: 'workspaceChanged', revision, folders });
    if (request) h.result(request, undefined, true);
    assert.deepEqual(await line(), { event: 'change', folders: indexed(folders), added, removed });
  }
  run('setup');
  assert.equal((await h.next('outputChannel')).label, 'Live Roots');
  assert.deepEqual(await line(), { event: 'ready', folders: indexed([first]), added: [], removed: [] });
  return { p, h, run, status, change, first, second, extra, file };
}

test('extension edits are reviewed and acknowledged in order, with live settings, locations, trust and search', async t => {
  const { p, h, run, status, change, first, second, extra } = await start(t);
  const before = await status();
  assert.deepEqual(before.values, [1, 1]);
  run('add', extra);
  const add = await h.next('workspaceFolders');
  assert.deepEqual(add, {
    requestId: add.requestId, type: 'workspaceFolders', extensionName: 'Live Roots', index: 1,
    deleteCount: 0, additions: [second], revision: 0,
  });
  await change(1, [first, second], [extra], [], add);
  const added = await status();
  assert.deepEqual(added.values, [0, 1, 2]);
  assert.deepEqual(added.changes, [added.values]);
  assert.deepEqual(added.locations, [p.root, extra]);
  assert.deepEqual(added.trusted, [true, true, false]);
  assert.equal(added.trusts, 1);
  assert.deepEqual(added.found, [join(extra, 'extra.js'), p.path]);
  run('reverse');
  const reverse = await h.next('workspaceFolders');
  assert.deepEqual(reverse.additions, [second, first]);
  assert.equal(reverse.revision, 1);
  await change(2, [second, first], [], [], reverse);
  const reversed = await status();
  assert.deepEqual(reversed.first, ['project', 1, true]);
  assert.deepEqual(reversed.locations, added.locations);
  assert.deepEqual(reversed.values, [0, 2, 1]);
  assert.equal(reversed.trusts, 1);
  assert.equal(reversed.name, 'Untitled (Workspace)');
  run('write', 1, 4);
  assert.deepEqual(await h.message(), [0, 2, 4]);
  assert.equal(JSON.parse(readFileSync(settings(p.root)))['roots.value'], 4);
  run('rename', 1, 'Renamed');
  const rename = await h.next('workspaceFolders');
  const renamed = { path: p.root, name: 'Renamed' };
  assert.deepEqual(rename.additions, [renamed]);
  await change(3, [second, renamed], [], [], rename);
  assert.deepEqual((await status()).first, ['Renamed', 1, true]);
  run('remove', 1);
  const remove = await h.next('workspaceFolders');
  assert.deepEqual([remove.index, remove.deleteCount, remove.additions, remove.revision], [1, 1, [], 3]);
  await change(4, [second], [], [p.root], remove);
  const after = await status();
  assert.equal(after.storage, before.storage);
  assert.deepEqual(after.values, [2, 2]);
  assert.deepEqual(after.trusted, [false, true, false]);
  assert.equal(after.trusts, 2);
  assert.deepEqual(after.found, [join(extra, 'extra.js')]);
  assert.equal(after.changes.length, 4);
  await h.stop();
});

test('native changes keep workspace file identity and rebind file watchers, settings and task sources', async t => {
  const { h, run, status, change, first, second, extra, file } = await start(t, true);
  const before = await status();
  renameSync(file, file + '.bak');
  writeFileSync(file, '{"folders":[],"settings":{"roots.value":5}}');
  await change(1, [first, second], [extra]);
  const added = await status();
  assert.deepEqual(added.changes, [[5, 1, 2]]);
  assert.equal(added.file, file);
  assert.deepEqual(added.trusted, [true, true, true]);
  h.send({ type: 'task', op: 'pick' });
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(item => item.description), ['project', 'Extra']);
  await change(2, [second], [], [first.path]);
  h.result(pick, pick.items[0].handle);
  h.send({ type: 'workspaceChanged', revision: 1, folders: [first] });
  h.send({ type: 'workspaceChanged', revision: 2, folders: [first] });
  h.send({ type: 'task', op: 'pick' });
  const current = await h.next('pick');
  assert.deepEqual(current.items.map(item => item.description), ['Extra']);
  h.result(current, 0, false);
  const watched = join(extra, 'new.watch');
  writeFileSync(join(first.path, 'removed.watch'), '');
  writeFileSync(watched, '');
  writeFileSync(settings(first.path), '{"roots.value":7}');
  writeFileSync(settings(extra), '{"roots.value":9}');
  let after;
  for (let i = 0; i < 40; i++) {
    await delay(100);
    after = await status();
    if (after.files.length && after.values[1] === 9) break;
  }
  assert.deepEqual(after.files, [watched]);
  assert.deepEqual(after.values, [5, 9]);
  assert.deepEqual(after.trusted, [false, true, true]);
  assert.equal(after.name, 'Team (Workspace)');
  assert.equal(after.storage, before.storage);
  assert.deepEqual(after.changes, [[5, 1, 2], [5, 2]]);
  assert.ok(!h.pendingTypes().includes('taskConfirm'));
  await h.stop();
});

test('denied and invalid edits restore retained folder references and never publish speculative changes', async t => {
  const { h, run, status, change, first, second, extra } = await start(t);
  await change(1, [first, second], [extra]);
  for (const command of ['reverse', 'rename', 'invalid']) {
    run(command);
    if (command !== 'invalid') h.result(await h.next('workspaceFolders'), undefined, false);
    assert.match((await h.next('error')).text, /failed to update workspace folders/);
    const state = await status();
    assert.deepEqual(state.folders, indexed([first, second]));
    assert.deepEqual(state.first, ['project', 0, true]);
    assert.equal(state.changes.length, 1);
  }
  assert.ok(!h.pendingTypes().includes('workspaceFolders'));
  await h.stop();
});

test('a superseded request cannot erase the next edit from a change listener', async t => {
  const { h, run, status, change, first, second, extra } = await start(t);
  run('race');
  assert.deepEqual(await h.message(), [true, false]);
  const superseded = await h.next('workspaceFolders');
  await change(1, [first, second], [extra]);
  const current = await h.next('workspaceFolders');
  assert.equal(current.revision, 1);
  h.result(superseded, undefined, false);
  const renamed = { ...first, name: 'Renamed' };
  const pending = await status();
  assert.equal(pending.accepted, true);
  assert.deepEqual(pending.folders, indexed([renamed, second]));
  await change(2, [renamed, second], [], [], current);
  assert.deepEqual((await status()).first, ['Renamed', 0, true]);
  await h.stop();
});

test('a folder selected in a terminal profile picker is never retargeted by index', async t => {
  const p = project(t);
  const second = join(p.dir, 'secondary');
  mkdirSync(second);
  const first = { path: p.root, name: 'App' }, extra = { path: second, name: 'Extra' };
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify([first, extra]) };
  const h = await launch(t, p, 'test/profile-fixture');
  h.send({
    type: 'command', id: 'workbench.action.terminal.newWithProfile',
    args: [{ id: 'fixture.process', extension: 'gpui.profile-fixture' }],
  });
  const folder = await h.next('pick');
  assert.equal(folder.items[1].label, 'Extra');
  h.send({ type: 'workspaceChanged', revision: 1, folders: [extra, first] });
  h.result(folder, 1);
  const { event } = await h.next('terminal');
  assert.equal(event.op, 'open');
  assert.equal(event.cwd, second);
  await h.stop();
});

test('workspaceContains can activate extensions on a newly added native root', async t => {
  const p = project(t);
  const extra = join(p.dir, 'extra');
  mkdirSync(extra);
  writeFileSync(join(extra, 'activation.marker'), '');
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'local', name: 'new-folder', version: '1.0.0', engines: { vscode: '^1.150.0' },
    main: 'test.cjs', activationEvents: ['workspaceContains:**/*.marker'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { window, workspace } = require('vscode');
    exports.activate = () => window.showInformationMessage(JSON.stringify(workspace.workspaceFolders.map(f => f.name)));
  `);
  const h = await launch(t, p, p.dir);
  h.send({ type: 'workspaceChanged', revision: 1,
    folders: [{ path: p.root, name: 'App' }, { path: extra, name: 'Library' }] });
  assert.deepEqual(await h.message(), ['App', 'Library']);
  await h.stop();
});
