// A window with several folders of another computer. A file of this one
// names them, with settings, tasks and debug configurations of its own.
import assert from 'node:assert/strict';
import { cpSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { buildServer } from '../build-server.mjs';
import { displayPath, launch, project } from './helpers.mjs';

const server = await buildServer();
const fixture = join(import.meta.dirname, 'remote-fixture'), boxed = join(import.meta.dirname, 'remote-debug');
const address = path => `vscode-remote://test%2Bbox${pathToFileURL(path).pathname.replace(/^\/([A-Z]):/i, (_, drive) => `/${drive.toLowerCase()}%3A`)}`;

const code = `const { commands, window, workspace, Uri } = require('vscode');
exports.activate = context => {
  const name = context.extension.id.slice(5), say = value => window.showInformationMessage(JSON.stringify(value));
  const look = () => ({ name: workspace.name, file: workspace.workspaceFile?.scheme, folders: workspace.workspaceFolders?.map(folder => [folder.uri.scheme, folder.name, folder.index]),
    where: workspace.getConfiguration('box').get('where'), own: workspace.workspaceFolders?.map(({ uri }) => workspace.getConfiguration('box', uri).get('where')) });
  context.subscriptions.push(commands.registerCommand(name + '.look', () => say(look())),
    commands.registerCommand(name + '.set', value => workspace.getConfiguration('box').update('where', value, false).then(() => say('done'), error => say(error.message))),
    commands.registerCommand(name + '.add', (...uris) => {
      const heard = workspace.onDidChangeWorkspaceFolders(({ added, removed }) => { heard.dispose(); say([added, removed].map(all => all.map(({ name }) => name))); });
      const ok = workspace.updateWorkspaceFolders(workspace.workspaceFolders.length, 0, ...uris.map(uri => ({ uri: Uri.parse(uri, true) })));
      if (!ok) { heard.dispose(); say('refused'); }
    }));
};`;

async function open(t, { file = true, beside = false, granted = true, names = ['api', 'web'] } = {}) {
  const there = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-'))), files = join(there, 'files');
  const p = project(t);
  t.after(async () => {
    for (const stop of p.hosts) await stop();
    rmSync(there, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  });
  const install = (dir, name, more) => {
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, 'package.json'), JSON.stringify({ publisher: 'test', name, version: '1.0.0', engines: { vscode: '^1.90.0' }, main: './main.js',
      contributes: { commands: ['look', 'set', 'add'].map(id => ({ command: name + '.' + id, title: id })),
        ...name === 'far' && { configuration: { properties: { 'box.where': { type: 'string', default: 'none', scope: 'resource' } } } } }, ...more }));
    writeFileSync(join(dir, 'main.js'), code);
  };
  const far = join(there, 'far'), farDebug = join(there, 'debug'), copy = join(p.dir, 'copy'), copyDebug = join(p.dir, 'copy-debug'), near = join(p.dir, 'near');
  install(far, 'far');
  install(copy, 'far');
  install(near, 'near', { extensionKind: ['ui'], capabilities: { untrustedWorkspaces: { supported: true } } });
  for (const dir of [farDebug, copyDebug]) cpSync(boxed, dir, { recursive: true });
  const put = (name, value) => {
    const path = join(files, name);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, typeof value === 'string' ? value : JSON.stringify(value));
  };
  for (const name of ['api', 'web', 'docs']) {
    put(name + '/.vscode/settings.json', { 'box.where': 'in ' + name, ...name === 'api' && { 'search.exclude': { out: true } } });
    put(name + '/.vscode/tasks.json', { version: '2.0.0', tasks: [{ label: 'Build ' + name, type: 'process', command: 'build', args: ['${workspaceFolder}'], problemMatcher: [] }] });
    put(name + '/out/main.ts', 'needle in out\n');
    put(name + '/src/main.ts', 'needle\n');
    put(name + '/app.js', '// over there\nadd(1, 2);\n');
  }
  // The file can be on this computer, or beside the folders.
  const path = join(beside ? files : p.dir, 'Far.code-workspace');
  writeFileSync(path, JSON.stringify({ ...beside ? { folders: names.map(path => ({ path })) } : { folders: names.map(name => ({ uri: address(join(files, name)) })), remoteAuthority: 'test+box' }, settings: { 'box.where': 'in the file' },
    tasks: { version: '2.0.0', tasks: [{ label: 'All', type: 'process', command: 'all', args: ['${workspaceFolder:web}'], problemMatcher: [] }] },
    launch: { configurations: [{ type: 'boxed', request: 'launch', name: 'Shared', program: '${workspaceFolder:web}/app.js', args: ['${workspaceFolderBasename:api}'] }] } }));
  const layout = { folders: names.map(name => ({ uri: address(join(files, name)), name })), ...file && { file: beside ? address(path) : path } };
  p.env = { CODE_GPUI_TASK_TERMINALS: '1', CODE_GPUI_WORKSPACE_FOLDERS: '[]', ...file && !beside && { CODE_GPUI_WORKSPACE_FILE: path }, CODE_GPUI_TEST_SERVER: server, CODE_GPUI_TEST_THERE: there,
    CODE_GPUI_RESTRICTED: JSON.stringify({ support: {}, inside: [], remote: 'test+box', granted, ...names.length === 1 && !file ? { folder: layout.folders[0] } : { layout },
      far: { first: 2, extensions: [{ location: address(far), builtin: false }, { location: address(farDebug), builtin: false }] } }) };
  const h = await launch(t, p, fixture, near, copy, copyDebug);
  h.send({ type: 'there', version: '1.150.0', commit: 'c1c08d4' });
  const run = (id, ...args) => h.send({ type: 'command', id, args });
  const look = async side => {
    run(side + '.look');
    return h.message();
  };
  const until = async (side, check) => {
    for (;;) {
      const seen = await look(side);
      if (check(seen)) return seen;
      await new Promise(done => setTimeout(done, 50));
    }
  };
  return { h, p, files, path, run, look, until, at: name => address(join(files, name)) };
}

/** Tasks come from all folders and from the file, and so do debug configurations. */
async function startAll({ h, files, at }) {
  h.send({ type: 'task', op: 'pick' });
  const pick = await h.take('All');
  const labels = pick.items.map(({ label, description }) => [label, description]);
  for (const label of ['Build api', 'Build web']) assert.ok(labels.some(row => row[0] === label), JSON.stringify(labels));
  assert.deepEqual(labels.find(([label]) => label === 'All'), ['All', 'Far.code-workspace']);
  const confirm = await h.next('taskConfirm');
  assert.deepEqual([confirm.command[0], displayPath(confirm.command[1])], ['all', displayPath(join(files, 'web'))]);
  h.result(confirm, false);

  const state = async (kind, check = () => true) => {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === kind && check(update)) return update;
    }
  };
  h.send({ type: 'debug', action: 'start', wanted: { name: 'Shared' }, file: at('api/app.js') });
  assert.equal((await state('output', ({ text }) => text.includes('The program runs'))).text, 'The program runs there. app.js begins with // over there\n');
  h.send({ type: 'debug', action: 'stop' });
  await state('state', ({ status }) => status === 'idle');
}

test('both sides see all folders with their settings', async t => {
  const opened = await open(t), { h, files, path, until, at } = opened;
  const own = ['in api', 'in web'];
  for (const [side, scheme] of [['far', 'file'], ['near', 'vscode-remote']]) {
    const seen = await until(side, ({ own }) => own?.[1] === 'in web');
    assert.deepEqual(seen, { name: 'Far (Workspace)', file: side === 'far' ? seen.file : 'file', folders: [[scheme, 'api', 0], [scheme, 'web', 1]], where: 'in the file', own });
  }

  // Each folder is searched with its own rules.
  let last = 0;
  const search = async more => {
    const id = ++last, found = [];
    h.send({ type: 'searchThere', id, query: { pattern: { pattern: 'needle' }, include: '', exclude: '', open: [], most: 100, ...more } });
    const end = await h.next('searchedThere');
    assert.deepEqual([end.id, end.error], [id, undefined]);
    while (h.pendingTypes().includes('foundThere')) found.push((await h.next('foundThere')).path);
    return found.map(uri => uri.slice(address(files).length + 1)).sort();
  };
  assert.deepEqual(await search(), ['api/src/main.ts', 'web/out/main.ts', 'web/src/main.ts']);
  assert.deepEqual(await search({ include: './web/src' }), ['web/src/main.ts']);
  assert.deepEqual(await search({ include: 'src' }), ['api/src/main.ts', 'web/src/main.ts']);

  await startAll(opened);

  // The file can change on this computer.
  const text = JSON.stringify({ folders: [{ uri: at('api') }, { uri: at('web') }], remoteAuthority: 'test+box', settings: { 'box.where': 'changed' } });
  writeFileSync(path, text);
  assert.deepEqual((await until('far', ({ where }) => where === 'changed')).own, own);
  await h.stop();
});

test('the file can be beside the folders', async t => {
  const opened = await open(t, { beside: true }), { h, path, run, look, until, at } = opened;
  const own = ['in api', 'in web'];
  for (const [side, scheme] of [['far', 'file'], ['near', 'vscode-remote']]) {
    const { name, ...seen } = await until(side, ({ own }) => own?.[1] === 'in web');
    assert.match(name, /^Far \(Workspace\) \[Test(: box)?]$/);
    assert.deepEqual(seen, { file: scheme, folders: [[scheme, 'api', 0], [scheme, 'web', 1]], where: 'in the file', own });
  }
  await startAll(opened);

  // Extensions change the file over there, and what somebody else changes counts too.
  const now = () => JSON.parse(readFileSync(path, 'utf8')), before = now();
  for (const side of ['near', 'far']) {
    run(side + '.set', 'by ' + side);
    assert.equal(await h.message(), 'done');
    assert.deepEqual(now(), { ...before, settings: { 'box.where': 'by ' + side } });
    for (const other of ['near', 'far']) assert.equal((await look(other)).where, 'by ' + side);
  }
  writeFileSync(path, JSON.stringify({ ...before, settings: { 'box.where': 'changed' } }));
  assert.deepEqual((await until('far', ({ where }) => where === 'changed')).own, own);

  // The name and the file stay when the last folder goes.
  h.send({ type: 'workspaceChanged', revision: 1, folders: [{ path: at('web'), name: 'web' }] });
  assert.deepEqual((await until('near', ({ own }) => own.length === 1)).own, ['in web']);
  h.send({ type: 'workspaceChanged', revision: 2, folders: [] });
  const { name, folders, where } = await until('near', ({ folders }) => !folders?.length);
  assert.deepEqual([name.slice(0, 15), folders, where], ['Far (Workspace)', [], 'changed']);
  rmSync(path);
  run('near.set', 'lost');
  assert.match(await h.message(), /Missing workspace file/);
  await h.stop();
});

test('folders come and go', async t => {
  const { h, run, look, until, at } = await open(t, { file: false, names: ['api'] });
  let seen = await until('far', ({ where }) => where === 'in api');
  assert.match(seen.name, /^api \[Test(: box)?]$/);
  assert.deepEqual(seen, { name: seen.name, folders: [['file', 'api', 0]], where: 'in api', own: ['in api'] });

  // An extension over there names a folder by its path, and one here by its address.
  let revision = 0;
  const names = ['api'];
  for (const [side, name] of [['far', 'web'], ['near', 'docs']]) {
    run(side + '.add', side === 'far' ? at(name).replace('vscode-remote://test%2Bbox', 'file://') : at(name));
    const edit = await h.next('workspaceFolders');
    assert.deepEqual([edit.index, edit.deleteCount, edit.additions.map(({ path }) => path)], [names.length, 0, [at(name)]]);
    names.push(name);
    h.send({ type: 'workspaceChanged', revision: ++revision, folders: names.map(name => ({ path: at(name), name })) });
    h.result(edit, true);
    assert.deepEqual(await h.message(), [[name], []]);
  }
  seen = await until('near', ({ own }) => own?.[2] === 'in docs');
  assert.deepEqual([seen.name, seen.own], ['Untitled (Workspace)', ['in api', 'in web', 'in docs']]);

  // Nobody can bring in another computer.
  run('near.add', 'vscode-remote://test%2Bother/x');
  assert.match((await h.next('error')).text, /Expected a workspace folder/);
  h.send({ type: 'workspaceChanged', revision: ++revision, folders: [{ path: at('docs'), name: 'docs' }] });
  // The one that was refused still listens.
  assert.deepEqual(await h.message(), [[], ['api', 'web']]);
  seen = await until('far', ({ own }) => own.length === 1);
  assert.deepEqual([seen.folders, seen.own], [[['file', 'docs', 0]], ['in docs']]);
  assert.deepEqual((await look('near')).folders, [['vscode-remote', 'docs', 0]]);
  await h.stop(/Error: Expected a workspace folder/);
});

test('without trust no settings of the folders or of their file count', async t => {
  const { h, look } = await open(t, { granted: false });
  const seen = await look('near');
  assert.deepEqual([seen.folders.length, seen.where, seen.own], [2, undefined, [null, null]]);
  await h.stop();
});
