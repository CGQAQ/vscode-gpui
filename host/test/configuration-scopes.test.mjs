import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const fixture = join(import.meta.dirname, 'configuration-fixture');
const json = path => JSON.parse(readFileSync(path, 'utf8'));
const put = (path, value) => { mkdirSync(join(path, '..'), { recursive: true }); writeFileSync(path, typeof value === 'string' ? value : JSON.stringify(value)); };

async function start(t, prepare = () => {}) {
  const p = project(t);
  prepare(p);
  const h = await launch(t, p, fixture);
  const run = (id, ...args) => { h.send({ type: 'command', id, args }); return h.message(); };
  const read = async (keys, at) => (await run('conf.read', keys, at)).values;
  const refused = async (...args) => (await run('conf.write', ...args)).error;
  return { p, h, run, read, refused, write: async (...args) => assert.equal((await run('conf.write', ...args)).error, undefined),
    file: name => join(p.root, '.vscode', name), changes: async () => (await run('conf.read', [])).changes };
}

test('settings without a default have the empty value of their type, and those of VS Code their usual one', async t => {
  const { h, read } = await start(t);
  assert.deepEqual(await read(['conf.flag', 'conf.count', 'conf.text', 'conf.list', 'conf.map', 'conf.any', 'conf.none', 'conf.usual', 'conf.nothing']),
    [false, 0, '', [], {}, null, null, 'yes', null]);
  const [exclude, eol, size, machine, launching, git] = await read(['files.exclude', 'files.eol', 'editor.fontSize', 'conf.machine', 'launch', 'git.enabled']);
  assert.deepEqual([exclude['**/.git'], exclude['**/*.made'], eol], [true, true, 'auto']);
  assert.notEqual(size, 99, 'An extension must not take over a setting.');
  assert.equal(machine, 'own');
  assert.deepEqual(launching, { configurations: [], compounds: [] });
  assert.equal(git, true);
  assert.deepEqual(await read(['chat.agent.enabled', 'unknown.key']), ['undefined', 'undefined']);
  await h.stop();
});

test('the files of a workspace have only the settings that are meant for them', async t => {
  const values = { conf: { machine: 'w', resource: 'w' }, 'conf.window': 'w', 'conf.everywhere': 'w', 'conf.movable': 'w', 'conf.own.thing': 1, '[typescript]': { 'conf.machine': 'w', 'conf.language': 'w' } };
  const keys = ['conf.window', 'conf.machine', 'conf.everywhere', 'conf.movable', 'conf.resource', 'conf.own.thing', 'conf.language'];
  const { h, read } = await start(t, p => put(join(p.root, '.vscode/settings.json'), values));
  assert.deepEqual(await read(keys, { folder: 0, language: 'typescript' }), ['w', 'own', 'own', 'w', 'w', 1, 'w']);
  await h.stop();

  // A folder of a workspace with several decides less.
  const other = await start(t, p => {
    const file = join(p.dir, 'all.code-workspace'), folders = [p.root, join(p.dir, 'second')];
    put(join(p.root, '.vscode/settings.json'), values);
    put(file, { folders: folders.map(path => ({ path })), settings: { 'conf.window': 'shared', 'conf.machine': 'shared' } });
    mkdirSync(folders[1], { recursive: true });
    p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(folders.map(path => ({ path, name: path }))), CODE_GPUI_WORKSPACE_FILE: file };
  });
  assert.deepEqual(await other.read(keys, { folder: 0, language: 'typescript' }), ['shared', 'own', 'own', 'w', 'w', 1, 'w']);
  await other.h.stop();
});

test('launch.json and tasks.json are settings', async t => {
  const { p, h, read, write, refused, file, changes } = await start(t, ({ root, dir }) => {
    put(join(root, '.vscode/launch.json'), '{\n  // Mine\n  "version": "0.2.0",\n  "configurations": [{ "name": "One" }],\n}');
    put(join(dir, 'state/tasks.json'), { version: '2.0.0', tasks: [{ label: 'everywhere' }] });
  });
  assert.deepEqual(await read(['launch.configurations', 'launch.compounds', 'tasks.tasks']), [[{ name: 'One' }], [], [{ label: 'everywhere' }]]);
  await changes();
  await write('launch.configurations', [{ name: 'Two' }], 'Workspace');
  assert.match(readFileSync(file('launch.json'), 'utf8'), /Mine[\s\S]*Two/);
  assert.deepEqual(await changes(), ['launch', 'launch.configurations']);
  assert.ok(!existsSync(file('settings.json')));
  await write('launch', { configurations: [{ name: 'Three' }] }, 'WorkspaceFolder', { folder: 0 });
  assert.deepEqual(json(file('launch.json')), { configurations: [{ name: 'Three' }] });
  await write('tasks.tasks', [{ label: 'here' }]);
  assert.deepEqual(json(file('tasks.json')), { version: '2.0.0', tasks: [{ label: 'here' }] });
  assert.deepEqual(await read(['tasks.tasks']), [[{ label: 'here' }]]);
  await write('tasks.tasks', [], 'Global');
  assert.deepEqual(json(join(p.dir, 'state/tasks.json')).tasks, []);
  assert.match(await refused('launch.configurations', [], 'Global'), /User Settings because launch/);
  // Broken files are only read.
  await changes();
  put(file('launch.json'), '{ "configurations": [{ "name": "Four" }], ');
  assert.match(await refused('launch.compounds', [], 'Workspace'), /launch configuration file.*errors/);
  assert.equal(readFileSync(file('launch.json'), 'utf8'), '{ "configurations": [{ "name": "Four" }], ');
  while (!(await changes()).includes('launch')) await new Promise(done => setTimeout(done, 100));
  assert.deepEqual(await read(['launch.configurations']), [[{ name: 'Four' }]]);
  await h.stop();
});

test('a workspace file has its launch configurations and tasks', async t => {
  let file;
  const { h, read, write } = await start(t, p => {
    const folders = [{ path: p.root, name: 'First' }, { path: join(p.dir, 'second'), name: 'Second' }];
    mkdirSync(folders[1].path);
    file = join(p.dir, 'all.code-workspace');
    put(file, { folders, settings: {}, launch: { configurations: [{ name: 'Shared' }] } });
    put(join(folders[1].path, '.vscode/launch.json'), { configurations: [{ name: 'Second' }] });
    p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(folders), CODE_GPUI_WORKSPACE_FILE: file };
  });
  assert.deepEqual(await read(['launch.configurations'], { folder: 0 }), [[{ name: 'Shared' }]]);
  assert.deepEqual(await read(['launch.configurations'], { folder: 1 }), [[{ name: 'Second' }]]);
  await write('launch.configurations', [{ name: 'New' }], 'Workspace');
  await write('tasks', { version: '2.0.0', tasks: [] }, 'Workspace');
  assert.deepEqual([json(file).launch, json(file).tasks], [{ configurations: [{ name: 'New' }] }, { version: '2.0.0', tasks: [] }]);
  await h.stop();
});

test('settings are refused where VS Code refuses them', async t => {
  const { p, h, write, refused, file } = await start(t);
  const at = { folder: 0, language: 'typescript' };
  assert.equal(await refused('nobody.knows', 1, 'Global'),
    'Unable to write to User Settings because nobody.knows is not a registered configuration.');
  await write('nobody.knows', null, 'Global');
  for (const key of ['conf.machine', 'conf.everywhere']) {
    assert.equal(await refused(key, 'x', 'Workspace'),
      `Unable to write ${key} to Workspace Settings. This setting can be written only into User settings.`);
    await write(key, 'x', 'Global');
  }
  assert.equal(await refused('conf.resource', 'x', 'WorkspaceFolder'), 'Unable to write to Folder Settings because no resource is provided.');
  assert.equal(await refused('conf.window', 'x', 'WorkspaceFolder', at),
    'Unable to write to Folder Settings because conf.window does not support the folder resource scope.');
  assert.equal(await refused('conf.resource', 'x', 'Workspace', at, true),
    'Unable to write to Language Settings because conf.resource is not a resource language setting.');
  assert.ok(!existsSync(file('settings.json')));
  await write('conf.language', 'x', 'Workspace', at, true);
  await write('conf.resource', 'x', 'WorkspaceFolder', at);
  await write('conf.movable', 'x', 'Workspace');
  const saved = { '[typescript]': { 'conf.language': 'x' }, 'conf.resource': 'x', 'conf.movable': 'x' };
  assert.deepEqual(json(file('settings.json')), saved);

  // Text that nobody saved yet would be lost.
  const text = '{ "conf.window": "mine" }', path = file('settings.json'), pos = { line: 0, character: 0 };
  h.send({ type: 'document', path, languageId: 'jsonc', version: 1, text, dirty: true, active: true, anchor: pos, activePosition: pos });
  assert.match(await refused('conf.window', 'x', 'Workspace'), /into workspace settings because the file has unsaved changes/);
  assert.deepEqual(json(path), saved);
  await h.stop();
});
