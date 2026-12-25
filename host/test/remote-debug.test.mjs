// Debugging and testing in a window with a folder of another computer. The
// debugger, its program and the tests say on which side they run.
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { cpSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { buildServer } from '../build-server.mjs';
import { displayPath, launch, project } from './helpers.mjs';

const server = await buildServer();
// Every server brings this extension along.
const ready = join(import.meta.dirname, '../dist/extensions/debug-server-ready');
const fixture = join(import.meta.dirname, 'remote-fixture'), boxed = join(import.meta.dirname, 'remote-debug');
const address = path => `vscode-remote://test%2Bbox${pathToFileURL(path).pathname.replace(/^\/([A-Z]):/i, (_, drive) => `/${drive.toLowerCase()}%3A`)}`;

const config = (name, more) => ({ type: 'boxed', request: 'launch', name, program: '${workspaceFolder}/app.js', ...more });
const launchJson = JSON.stringify({ configurations: [
  config('Start', { args: ['${workspaceFolderBasename}', '${env:CODE_GPUI_SIDE}${env:CODE_GPUI_ONLY_HERE}', '${input:what}'],
    [{ darwin: 'osx', win32: 'windows' }[process.platform] ?? 'linux']: { own: true } }),
  config('Server', { with: 'server' }), config('Pipe', { with: 'pipe' }), config('Inline', { with: 'extension' }),
  config('Terminal', { console: 'integratedTerminal', cwd: 'sub' }), config('Outside', { console: 'externalTerminal' }),
  config('Prepared', { preLaunchTask: 'Prepare' }), { type: 'boxed', request: 'attach', name: 'Attach', program: '${workspaceFolder}/app.js', processId: '${command:PickProcess}' },
  { type: 'near', request: 'launch', name: 'Near', program: '${workspaceFolder}/app.js', with: 'extension' },
], compounds: [{ name: 'Both', configurations: ['Server', 'Inline'], stopAll: true }],
inputs: [{ id: 'what', type: 'promptString', description: 'What?' }] });

async function setup(t, configurations = []) {
  const there = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-'))), files = join(there, 'files');
  const p = project(t);
  t.after(async () => {
    for (const stop of p.hosts) await stop();
    rmSync(there, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  });
  const far = join(there, 'far'), copy = join(p.dir, 'copy'), near = join(p.dir, 'near');
  for (const dir of [far, copy, near]) cpSync(boxed, dir, { recursive: true });
  const manifest = JSON.parse(readFileSync(join(near, 'package.json'), 'utf8'));
  manifest.contributes.debuggers[0] = { type: 'near', label: 'Near', runtime: 'node', program: './adapter.cjs' };
  writeFileSync(join(near, 'package.json'), JSON.stringify({ ...manifest, name: 'near', extensionKind: ['ui'], contributes: { debuggers: manifest.contributes.debuggers } }));
  mkdirSync(join(files, '.vscode'), { recursive: true });
  mkdirSync(join(files, 'sub'));
  writeFileSync(join(files, '.vscode/launch.json'), configurations.length ? JSON.stringify({ configurations }) : launchJson);
  writeFileSync(join(files, '.vscode/tasks.json'), JSON.stringify({ version: '2.0.0', tasks: [{ label: 'Prepare', type: 'process', command: 'prepare', args: ['${workspaceFolder}'], problemMatcher: [] }] }));
  writeFileSync(join(files, 'app.js'), '// over there\nadd(1, 2);\n');
  // The same name on this computer must not matter.
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/launch.json'), JSON.stringify({ configurations: [config('Here')] }));
  p.env = { CODE_GPUI_TASK_TERMINALS: '1', CODE_GPUI_ONLY_HERE: 'of this computer', CODE_GPUI_WORKSPACE_FOLDERS: '[]', CODE_GPUI_TEST_SERVER: server, CODE_GPUI_TEST_THERE: there,
    CODE_GPUI_RESTRICTED: JSON.stringify({ support: {}, inside: [], remote: 'test+box', granted: true, folder: { uri: address(files), name: 'files' },
      far: { first: 2, extensions: [{ location: address(far), builtin: false }, { location: address(ready), builtin: true }] } }) };
  const h = await launch(t, p, fixture, near, copy, ready);
  h.send({ type: 'there', version: '1.150.0', commit: 'c1c08d4' });
  const action = (action, data) => h.send({ type: 'debug', action, ...data });
  const until = async (kind, check = () => true) => {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === kind && check(update)) return update;
    }
  };
  const folder = address(files), app = address(join(files, 'app.js'));
  return { h, p, files, folder, app, action, until,
    start: (name, more) => action('start', { wanted: { name, folder }, file: app, ...more }),
    says: text => until('output', ({ text: found }) => found.includes(text)),
    ends: () => until('state', ({ status }) => status === 'idle') };
}

test('a program of a folder on another computer is debugged there', async t => {
  const { h, files, folder, app, action, until, start, says, ends } = await setup(t);
  action('launch');
  assert.deepEqual((await until('launch')).launch, { name: 'Start', folder, type: 'boxed' });
  action('points', { added: [{ id: 'one', path: app, line: 2 }] });
  await until('points', ({ points }) => points[0]?.path === app);

  // Its file and all of its variables are those of that computer.
  start('Start');
  h.result(await h.next('pick'), 'typed');
  await until('points', ({ points }) => points[0]?.verified);
  const line = await says('The program runs');
  assert.equal(line.text, 'The program runs there. app.js begins with // over there\n');
  assert.deepEqual(line.source, { name: 'app.js', path: app, line: 2, column: 1 });
  const stack = await until('stack');
  assert.deepEqual(stack.frames.map(({ path, place, uri }) => [path, place, uri?.split(':')[0]]),
    [[app, undefined, undefined], [undefined, 'gone.js', undefined], [undefined, 'made.js', 'debug']]);
  assert.deepEqual((await until('variables', ({ parent }) => parent === 1)).items[0].value, 'there');

  // Everything that names a file has its address, and the debugger gets a path.
  h.send({ type: 'document', active: true, path: app, text: '// over there\nadd(1, 2);\n', version: 1, dirty: false, languageId: 'javascript', activePosition: { line: 1, character: 1 } });
  h.send({ type: 'language', feature: 'hover', path: app, version: 1, id: 1, position: { line: 1, character: 1 }, debugContext: stack.context });
  assert.match((await h.next('lookup')).markdown.replaceAll('\\\\', '/').replaceAll('\\', ''), /files\/app\.js/);
  action('locations', { path: app, lines: [2] });
  assert.deepEqual((await until('locations')).columns, [3]);
  action('disassemble', { id: 1, reference: '0x10', first: 0, count: 2 });
  assert.deepEqual((await until('instructions')).items.map(item => item.path), [app, app]);
  action('readMemory', { id: 1, reference: '0x20', offset: 0, count: 8 });
  assert.equal(Buffer.from((await until('memory')).data, 'base64').toString(), 'there');
  action('scripts', { value: true });
  const { sessions } = await until('scripts', ({ sessions }) => sessions[0]?.rows.length);
  assert.deepEqual(sessions[0].rows.map(({ parts }) => parts), [['app.js'], ['lib', 'part.js']]);
  assert.equal(displayPath(sessions[0].rows[0].path), displayPath(join(files, 'app.js')));
  action('repl', { expression: 'config', context: stack.context });
  const got = JSON.parse((await until('output', ({ value }) => value)).text);
  assert.deepEqual([displayPath(got.program), displayPath(got.cwd), got.args, got.own, got.resolved],
    [displayPath(join(files, 'app.js')), displayPath(files), ['files', 'there', 'typed'], true, 'there file']);

  // A restart takes what the file over there says by then.
  writeFileSync(join(files, '.vscode/launch.json'), launchJson.replace('"${workspaceFolderBasename}"', '"changed"'));
  action('restart');
  h.result(await h.next('pick'), 0);
  h.result(await h.next('pick'), 'again');
  await says('The program runs there.');
  const { context } = await until('stack');
  action('repl', { expression: 'config', context });
  assert.deepEqual(JSON.parse((await until('output', ({ value }) => value)).text).args, ['changed', 'there', 'again']);
  action('stop');
  await ends();

  // A debugger is reached there in every way, and one of this computer stays here.
  for (const [name, text] of [['Server', 'The server runs there.'], ['Pipe', 'The pipe runs there.'], ['Inline', 'The extension runs there.'], ['Near', 'The extension runs here.']]) {
    start(name);
    await says(text);
    if (name !== 'Near') await until('stack');
    action('stop');
    await ends();
  }
  start('Attach');
  const command = await h.next('taskConfirm');
  assert.equal(command.command[0], 'boxed.pickProcess');
  h.result(command, true);
  await says('Attached to a process there');
  action('stop');
  await ends();
  start('Both');
  await until('sessions', ({ sessions }) => sessions.length === 2 && sessions.every(({ status }) => status === 'paused'));
  action('stop');
  await ends();
  await h.stop();
});

test('what a program needs first and its terminal are on the other computer', async t => {
  const { h, files, folder, action, until, start, says, ends } = await setup(t);
  const terminal = async op => {
    let event;
    do event = (await h.next('terminal')).event; while (event.op !== op);
    return event;
  };
  const root = displayPath(files);
  start('Terminal');
  const review = await h.next('debugTerminalReview');
  assert.deepEqual([review.config.far, displayPath(review.config.cwd), review.config.env, review.config.args.at(-1), review.config.external],
    [true, join(root, 'sub'), { BOXED: 'yes', CODE_GPUI_ONLY_HERE: null }, 'two words', false]);
  h.result(review, true);
  h.result(await h.next('startDebugTerminal'), 7);
  await says('The program has a number: true.');
  action('stop');
  await h.next('closeDebugTerminal');
  await ends();
  start('Terminal');
  h.result(await h.next('debugTerminalReview'), true);
  h.result(await h.next('startDebugTerminal'), 'There is no such program.', false);
  await says('No terminal: There is no such program.');
  action('stop');
  await ends();
  // A window over there would help nobody.
  start('Outside');
  await says('No terminal: A program on another computer can only run in the integrated terminal.');
  action('stop');
  await ends();

  h.send({ type: 'defaultShell', name: 'bash', path: '/bin/bash', args: [] });
  start('Prepared');
  const confirm = await h.next('taskConfirm');
  assert.deepEqual([confirm.command[0], displayPath(confirm.command[1])], ['prepare', root]);
  h.result(confirm, true);
  const open = await terminal('open');
  h.send({ type: 'terminal', id: open.id, op: 'pid', pid: 7 });
  h.send({ type: 'terminal', id: open.id, op: 'exit', code: 0 });
  await says('The program runs there.');
  action('stop');
  await ends();

  // A debugger there finds configurations, and a new file is written there.
  action('chooseLaunch');
  const picker = await h.next('pick');
  assert.ok(!picker.items.some(({ label }) => label === 'Here'));
  h.result(picker, picker.items.findIndex(({ label }) => label === 'Boxed…'));
  const found = await h.next('pick');
  assert.deepEqual(found.items.map(({ label }) => label), ['Found there']);
  h.result(found, 0);
  await says('The program runs there.');
  action('stop');
  await ends();
  const file = join(files, '.vscode/launch.json');
  rmSync(file);
  h.send({ type: 'save', path: address(file) });
  assert.equal((await until('launch')).launch, undefined);
  action('configure');
  const shown = await h.next('open', 'pick');
  if (shown.type === 'pick') h.result(shown, shown.items.findIndex(({ label }) => label === 'Boxed'));
  const event = shown.type === 'pick' ? await h.next('open') : shown;
  assert.equal(event.path, address(file));
  assert.match(readFileSync(file, 'utf8'), /"name": "Suggested"/);
  assert.deepEqual((await until('launch')).launch, { name: 'Suggested', folder, type: 'boxed' });
  h.result(event, null, false);
  await h.stop(/Error: Cannot open .*/g);
});

test('the page of a server that is ready has an address of this computer', async t => {
  const site = createServer(({ url }, reply) => reply.end('debugged ' + url));
  await new Promise(resolve => site.listen(0, '127.0.0.1', resolve));
  t.after(() => site.close());
  const url = `http://127.0.0.1:${site.address().port}/a?b=c`;
  const { h, start, says, action, ends } = await setup(t, [config('Ready', { url, serverReadyAction: { pattern: 'Listening on (.*)', uriFormat: '%s' } })]);
  // No file has to be open for that.
  start('Ready', { file: null });
  await says('Listening on ' + url);
  const page = await h.next('openExternal');
  assert.notEqual(page.url, url);
  assert.equal(await (await fetch(page.url)).text(), 'debugged /a?b=c');
  h.result(page, true);
  action('stop');
  await ends();
  await h.stop();
});

test('debugging ends together with the connection', async t => {
  const { h, action, app, until, start, ends } = await setup(t);
  action('points', { added: [{ id: 'one', path: app, line: 2 }] });
  start('Start');
  h.result(await h.next('pick'), 'typed');
  const { context } = await until('stack');
  // A short break changes nothing.
  h.command('remote-test.cut');
  h.command('remote-test.mend');
  action('repl', { expression: 'side', context });
  assert.equal((await until('output', ({ value }) => value)).text, 'there');
  h.command('boxed.end');
  // The broken line can say something first.
  while ((await h.next('error')).text !== 'Debug adapter: Extension host shut down');
  await ends();
  await h.stop(/Error:/g);
});

test('tests run, stop and count on the other computer', async t => {
  const { h, app, until, says, action, ends } = await setup(t);
  const state = async check => {
    for (;;) {
      const { snapshot } = await h.next('testing');
      if (check(snapshot)) return snapshot;
    }
  };
  h.send({ type: 'testing', op: 'open' });
  const { items: [item] } = await state(({ items }) => items.length);
  assert.deepEqual([item.label, item.path, item.line], ['adds', app, 1]);
  h.command('testing.runAll');
  for (let place; !place;) {
    const { runs } = await h.next('testResults');
    place = runs.flatMap(run => run.tests.flatMap(test => test.messages.map(message => message.location?.path)))[0];
    if (place) assert.equal(place, app);
  }
  await state(({ items, running }) => !running && items[0].state === 'failed');
  h.command('testing.coverageAll');
  const { files: [file] } = await h.next('testCoverage');
  assert.deepEqual([file.path, file.covered, file.total], [app, 1, 2]);
  h.send({ type: 'testing', op: 'coverageDetails', id: file.id, request: 1 });
  assert.deepEqual((await h.next('testCoverageDetails')).entries.map(({ count, start }) => [count, start.line]), [[1, 0], [0, 1]]);
  action('points', { added: [{ id: 'one', path: app, line: 2 }] });
  h.command('testing.debugAll');
  h.result(await h.next('pick'), 0);
  await says('The program runs there.');
  await until('stack', ({ frames }) => frames[0].path === app);
  action('stop');
  await ends();
  await h.stop();
});
