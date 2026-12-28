// The debugger for Node.js as an extension of the editor.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { join } from 'node:path';
import test from 'node:test';
import { setTimeout as delay } from 'node:timers/promises';
import { findBrowser } from '../extensions/javascript-debug/browser.mjs';
import { isServerOf, showsPage } from '../src/debug/pages.mjs';
import { displayPath, launch, project } from './helpers.mjs';

const own = 'javascript-debug';
const browser = ['msedge', 'chrome'].find(kind => { try { return findBrowser(kind); } catch { return undefined; } });

async function freePort() {
  const server = createServer().listen(0, 'localhost');
  await once(server, 'listening');
  const { port } = server.address();
  server.close();
  return port;
}

async function start(t, files, extensions = own) {
  const p = project(t), at = name => join(p.root, name);
  for (const [name, text] of Object.entries(files)) {
    mkdirSync(join(at(name), '..'), { recursive: true });
    writeFileSync(at(name), typeof text === 'string' ? text : JSON.stringify(text));
  }
  p.env = { CODE_GPUI_BUILTIN_EXTENSIONS: extensions };
  const h = await launch(t, p), updates = [];
  const show = (name, languageId = 'javascript') => h.send({ type: 'document', path: at(name), version: 1, languageId, text: files[name], active: true, dirty: false });
  async function until(kind, matches = () => true) {
    for (;;) {
      const index = updates.findIndex(update => update.kind === kind && matches(update));
      if (index >= 0) return updates.splice(index, 1)[0];
      const { update } = await h.next('debug');
      updates.push(update);
    }
  }
  return { h, p, at, show, until, action: (action, data = {}) => h.send({ type: 'debug', action, ...data }) };
}

/** A program in a terminal that has these variables. */
function run(t, name, { root }, env) {
  const child = spawn(process.execPath, [name], { cwd: root, env: { ...process.env, ...env } });
  t.after(() => child.kill());
  child.text = '';
  child.stdout.setEncoding('utf8').on('data', text => { child.text += text; });
  return child;
}

test('the commands of the debugger take a profile and show it', async t => {
  const { h, p, at, show, until, action } = await start(t, { 'app.js': 'setInterval(function tick() {\n  const end = Date.now() + 4;\n  while (Date.now() < end);\n}, 8);\nconsole.log("ready");\n' });
  show('app.js');
  h.command('extension.js-debug.startProfile');
  assert.match((await h.told()).text, /Start a JavaScript program/);
  action('start', { file: at('app.js') });
  await until('output', ({ text }) => text.includes('ready'));
  h.command('extension.js-debug.startProfile');
  await h.take(row => row.label === 'CPU Profile');
  await h.take('Duration');
  h.result(await h.next('pick'), '0.3');
  const { path } = await h.next('open');
  assert.match(path, /profile-[\d-]+\.cpuprofile$/);
  assert.equal(displayPath(join(path, '..')), displayPath(p.root));
  const { nodes, $vscode } = JSON.parse(readFileSync(path, 'utf8'));
  assert.ok(nodes.length && $vscode.locations.some(({ callFrame, locations }) => callFrame.functionName === 'tick' && locations[0].lineNumber === 0));
  // The second one ends by hand.
  h.command('extension.js-debug.startProfile');
  await h.take('Heap Profile');
  await h.take('Manual');
  await delay(300);
  h.command('extension.js-debug.stopProfile');
  assert.match((await h.next('open')).path, /\.heapprofile$/);
  action('stop');
});

test('an open file is debugged without a configuration', async t => {
  const { h, at, show, until, action } = await start(t, { 'app.js': 'const n = 41;\nconsole.log("answer", n + 1);\n' });
  show('app.js');
  action('toggle', { path: at('app.js'), line: 2 });
  await until('points');
  action('start', { file: at('app.js') });
  const { frames: [top, inner] } = await until('stack');
  assert.deepEqual([displayPath(top.path), top.line, top.canRestart, inner.quiet], [displayPath(at('app.js')), 2, true, true]);
  await until('points', ({ points }) => points[0].verified);
  const { items } = await until('variables', ({ items }) => items.some(({ name }) => name === 'n'));
  assert.equal(items.find(({ name }) => name === 'n').value, '41');
  action('evaluate');
  h.result(await h.next('pick'), 'n * 2');
  await until('output', ({ text }) => text === '82');
  action('continue');
  const said = await until('output', ({ text }) => text.includes('answer 42'));
  assert.deepEqual([said.source.line, said.source.name], [2, 'app.js']);
  await until('state', ({ status }) => status === 'idle');

  action('start', { file: at('app.js'), options: { noDebug: true } });
  await until('output', ({ text }) => text.includes('answer 42'));
  await until('state', ({ status }) => status === 'idle');
  await h.stop();
});

test('a new launch file has the main program, and the list of debuggers has the scripts', async t => {
  const { h, p, action } = await start(t, { 'package.json': { main: './lib/index.js', scripts: { build: 'node build.js', 'my test': 'node --test' } }, 'lib/index.js': '' });
  action('configure');
  const debuggers = await h.next('pick');
  assert.deepEqual(debuggers.items.map(({ label }) => label), ['Node.js', 'VS Code Extension Development', 'Web App (Chrome)', 'Web App (Edge)']);
  h.result(debuggers, 0);
  const open = await h.next('open'), text = readFileSync(join(p.root, '.vscode/launch.json'), 'utf8');
  h.send({ type: 'document', path: open.path, version: 1, active: true, text, languageId: 'jsonc' });
  h.result(open);
  assert.deepEqual(JSON.parse(text.replace(/^\s*\/\/.*$/gm, '')).configurations,
    [{ type: 'node', request: 'launch', name: 'Launch Program', skipFiles: ['<node_internals>/**'], program: '${workspaceFolder}/lib/index.js' }]);
  h.command('workbench.action.debug.selectandstart');
  await h.take(({ label }) => label === 'Node.js…');
  const list = await h.next('pick');
  assert.deepEqual(list.items.map(({ label }) => label), ['JavaScript Debug Terminal', 'Run Script: build', 'Run Script: my test', 'Run Current File']);
  h.result(list, undefined, false);
  await h.stop();
});

test('the folder of an extension is debugged in a window of its own', async t => {
  const about = { name: 'bird', publisher: 'local', version: '1.0.0', main: './dist/main.js', engines: { vscode: '^1.100.0' } };
  const { h, p, action } = await start(t, { 'package.json': about });
  h.command('workbench.action.debug.selectandstart');
  await h.take(({ label }) => label === 'Node.js…');
  const list = await h.next('pick');
  assert.equal(list.items[0].label, 'Run Extension');
  h.result(list, undefined, false);

  action('configure');
  await h.take('VS Code Extension Development');
  const open = await h.next('open'), text = readFileSync(join(p.root, '.vscode/launch.json'), 'utf8');
  h.send({ type: 'document', path: open.path, version: 1, active: true, text, languageId: 'jsonc' });
  h.result(open);
  const [row] = JSON.parse(text.replace(/^\s*\/\/.*$/gm, '')).configurations;
  assert.deepEqual([row.type, row.args, row.outFiles[0]], ['extensionHost', ['--extensionDevelopmentPath=${workspaceFolder}'], '${workspaceFolder}/dist/**/*.js']);
  await h.stop();
});

test('every program in the debug terminal gets a session', async t => {
  const { h, p, at, until, action, show } = await start(t, { 'app.js': 'console.log("one");\nconsole.log(process.argv0 ? "two" : "");\n', 'package.json': { scripts: { go: 'node app.js' } } });
  show('app.js');
  action('toggle', { path: at('app.js'), line: 2 });
  h.command('extension.js-debug.npmScript');
  const { event } = await h.next('terminal');
  assert.deepEqual([event.op, event.name], ['open', 'JavaScript Debug Terminal']);
  assert.match(event.env.NODE_OPTIONS, /--require ".*bootloader\.cjs"/);
  h.send({ type: 'terminal', op: 'opened', id: event.id });
  const typed = [];
  while (!typed.join('').includes('npm run go')) typed.push((await h.next('terminal')).event.text ?? '');
  // An address of this computer opens with the debugger there. Others are links as usual.
  h.send({ type: 'terminal', id: event.id, op: 'links', session: 1, line: 'on http://localhost:5173/, https://example.com and http://127.0.0.1:80/a.' });
  let links;
  do ({ event: { links } } = await h.next('terminal')); while (!links);
  assert.deepEqual(links.map(({ startIndex, length, label }) => [startIndex, length, label]), [[3, 22, 'Debug URL'], [51, 21, 'Debug URL']]);
  for (let i = 0; i < 2; i++) {
    const child = run(t, 'app.js', p, event.env), ended = once(child, 'close');
    const { frames: [top] } = await until('stack');
    assert.deepEqual([top.line, child.text], [2, i ? 'one\n' : 'one\n']);
    action('continue');
    await ended;
    assert.equal(child.text, 'one\ntwo\n');
    await until('state', ({ status }) => status === 'idle');
  }
  await h.stop();
});

test('the scripts of a package file have a way to debug them', async t => {
  const text = '{\n  "name": "farm",\n  "scripts": {\n    "go": "node app.js",\n    "end": "node end.js"\n  }\n}\n';
  const { h, at, show } = await start(t, { 'package.json': text, '.vscode/settings.json': { 'debug.javascript.codelens.npmScripts': 'all' } });
  show('package.json', 'json');
  while (!(await h.next('refreshCodeLenses')).enabled);
  h.send({ type: 'codeLenses', session: 1, path: at('package.json'), version: 1 });
  const { items } = await h.next('codeLenses');
  assert.deepEqual(items.map(({ line, title }) => [line, title.replace(/^\W+(debug-start\)\s*)?/, '')]), [[3, 'Debug'], [4, 'Debug']]);
  h.send({ type: 'runCodeLens', session: 1, index: 1 });
  const { event } = await h.next('terminal');
  h.send({ type: 'terminal', op: 'opened', id: event.id });
  const typed = [];
  while (!typed.join('').includes('npm run end')) typed.push((await h.next('terminal')).event.text ?? '');
  await h.stop();
});

test('Auto Attach reaches the programs of every terminal', async t => {
  const { h, p, until, action } = await start(t, { '.vscode/settings.json': { 'debug.javascript.autoAttachFilter': 'smart' }, 'app.js': 'debugger;\n', 'node_modules/other/app.js': 'debugger;\n' }, own + ',debug-auto-launch');
  let env;
  while (!env) {
    const { changes } = (await h.next('terminalEnvironment')).folders[0];
    if (changes?.length > 1) env = Object.fromEntries(changes.map(({ variable, value }) => [variable, value.trim()]));
  }
  // The next line counts for programs in the project, but not for those of others.
  const other = run(t, 'node_modules/other/app.js', p, env);
  await once(other, 'close');
  const child = run(t, 'app.js', p, env), ended = once(child, 'close');
  assert.equal((await until('stack')).frames[0].line, 1);
  assert.equal((await until('sessions', ({ sessions }) => sessions.length)).sessions[0].name, 'app.js');
  action('continue');
  await ended;
  await h.stop();
});

test('a program that runs already is chosen from a list', async t => {
  const { h, p, until, action } = await start(t, { 'waits.js': 'setInterval(() => {}, 20);\n' });
  const child = run(t, 'waits.js', p);
  h.command('extension.js-debug.attachNodeProcess');
  const list = await h.rows();
  const row = list.items.find(({ description }) => description.startsWith('process id: ' + child.pid));
  assert.equal(row.label, 'waits.js');
  h.result(list, list.options?.live ? [row.handle] : row.handle);
  await until('state', ({ status }) => status === 'running');
  action('evaluate');
  h.result(await h.next('pick'), 'process.pid');
  await until('output', ({ text }) => text === String(child.pid));
  action('disconnect');
  await until('state', ({ status }) => status === 'idle');
  assert.equal(child.exitCode, null);
  child.kill();
  await once(child, 'close');
  await h.stop();
});

test('a page and its server are debugged together', { skip: !browser && 'There is no Chrome or Edge here' }, async t => {
  const port = await freePort();
  const { h, at, show, until, action } = await start(t, {
    '.vscode/launch.json': { configurations: [{ type: browser, request: 'launch', name: 'Page', url: `http://localhost:${port}/`, webRoot: '${workspaceFolder}/web',
      runtimeArgs: ['--headless=new'], timeout: 60000, sourceMapPathOverrides: { 'lib:*': '${webRoot}/*' }, server: { program: '${workspaceFolder}/server.js' } }] },
    'server.js': `const { readFileSync } = require('node:fs');
require('node:http').createServer((ask, answer) => {
  const name = ask.url === '/' ? '/index.html' : ask.url;
  answer.setHeader('Content-Type', name.endsWith('.js') ? 'text/javascript' : 'text/html');
  try { answer.end(readFileSync(__dirname + '/web' + name)); } catch { answer.writeHead(404).end(); }
}).listen(${port});
`,
    'web/index.html': '<!doctype html><title>My page</title><script src="page.js"></script>',
    'web/page.js': 'const n = 20;\ndocument.body ??= document.createElement("body");\nconsole.log("page", n + 1);\n',
  });
  show('web/page.js');
  action('toggle', { path: at('web/page.js'), line: 3 });
  await until('points');
  action('start', { file: at('web/page.js') });
  // Nobody is asked about the server, since the configuration names it.
  await h.take(({ label }) => label === 'Page');
  const { frames: [top] } = await until('stack', ({ frames }) => frames[0]?.path);
  assert.deepEqual([displayPath(top.path), top.line], [displayPath(at('web/page.js')), 3]);
  action('evaluate');
  h.result(await h.next('pick'), 'document.title + n');
  await until('output', ({ text }) => text.includes('My page20'));
  action('continue');
  await until('output', ({ text }) => text.includes('page 21'));
  action('stop');
  await until('state', ({ status }) => status === 'idle');
  await h.stop();
});

test('an HTML file asks for its browser, and addresses can be opened with the debugger', async t => {
  const { h, at, show, action } = await start(t, { 'index.html': '<!doctype html>' });
  show('index.html', 'html');
  action('start', { file: at('index.html') });
  const browsers = await h.next('pick');
  assert.deepEqual([browsers.title, ...browsers.items.map(({ label }) => label)], ['Select debugger', 'Web App (Chrome)', 'Web App (Edge)']);
  h.result(browsers, undefined, false);
  h.command('extension.js-debug.debugLink');
  const box = await h.next('pick');
  assert.equal(box.options.prompt, 'Address of the page to debug');
  h.result(box, 'example.com');
  // Pages of other computers need a yes.
  const [row, other] = (await h.next('pick')).items;
  assert.deepEqual([row.label, other], ['example.com', undefined]);
  await h.stop();
});

test('only pages of this computer and the servers of pages start without a question', () => {
  const page = { type: 'pwa-msedge', request: 'launch', name: 'Browser Debug', url: 'http://localhost:3000/a?b', webRoot: 'C:/w' };
  assert.equal(showsPage(page), true);
  for (const url of ['https://127.0.0.1', 'http://[::1]:80/']) assert.equal(showsPage({ ...page, url }), true);
  for (const more of [{ url: 'http://localhost.example.com' }, { url: 'http://localhost@example.com' }, { url: 'file:///C:/a.html' }, { url: undefined }, { type: 'node' }, { request: 'attach' },
    { runtimeExecutable: 'a.exe' }, { runtimeArgs: ['--x'] }, { server: {} }, { preLaunchTask: 'x' }]) assert.equal(showsPage({ ...page, ...more }), false);
  const server = { program: 'a.js', args: ['1'] }, run = { ...server, type: 'node', request: 'launch', name: 'Server', cwd: 'C:/w', __server: 1 };
  assert.equal(isServerOf({ ...page, server }, run), true);
  assert.equal(isServerOf({ ...page, server: { command: 'npm start' } }, { command: 'npm start', type: 'node-terminal', request: 'launch', name: 'Server' }), true);
  for (const more of [{ program: 'b.js' }, { args: ['2'] }, { type: 'x' }, { env: {} }, { preLaunchTask: 'x' }]) assert.equal(isServerOf({ ...page, server }, { ...run, ...more }), false);
  assert.equal(isServerOf({ ...page, server }, { ...run, program: undefined }), false);
  assert.equal(isServerOf(page, run), false);
  assert.equal(isServerOf({ type: 'node', request: 'launch', server }, run), false);
});

test('the debugger of VS Code takes its place when somebody installs it', async t => {
  const p = project(t), dir = join(p.dir, 'theirs');
  mkdirSync(dir);
  writeFileSync(join(dir, 'package.json'), JSON.stringify({ name: 'js-debug', publisher: 'ms-vscode', version: '1.0.0', engines: { vscode: '^1.100.0' }, contributes: { debuggers: [{ type: 'pwa-node', label: 'Theirs' }] } }));
  p.env = { CODE_GPUI_BUILTIN_EXTENSIONS: own };
  let h = await launch(t, p, dir);
  assert.deepEqual(h.ready.builtins, []);
  await h.stop();
  p.env.CODE_GPUI_DISABLED_EXTENSIONS = '["ms-vscode.js-debug"]';
  h = await launch(t, p, dir);
  assert.deepEqual(h.ready.builtins.map(({ id }) => id), ['gpui.javascript-debug']);
  await h.stop();
});
