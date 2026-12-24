import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import test from 'node:test';
import { createProfiler, shares } from '../src/profiler.mjs';
import { launch, project } from './helpers.mjs';

const known = (value, fsPath, fields) => ({
  identifier: { value }, name: value, main: './index.cjs', extensionLocation: { scheme: 'file', fsPath }, ...fields,
});

test('a profile is shared out among extensions, the host and the engine', () => {
  const dir = join(tmpdir(), 'Some Folder');
  const url = path => pathToFileURL(join(dir, path)).href;
  const frame = (id, functionName, url = '', children) => ({ id, callFrame: { functionName, url }, children });
  const profile = {
    nodes: [
      frame(1, '(root)', '', [2, 3, 4, 5, 6]), frame(2, '(program)'), frame(3, '(garbage collector)'), frame(4, '(idle)'),
      frame(5, 'run', 'file:///host.mjs', [7]), frame(6, 'other', url('one-more/index.js')),
      frame(7, 'activate', url('one/index.js'), [8]), frame(8, 'read', 'node:fs'),
    ],
    samples: [2, 3, 4, 5, 7, 8, 6, 99],
    timeDeltas: [10, 20, 1000, 40, 80, 160, 320, 5],
  };
  const extensions = [known('a.one', join(dir, 'one')), known('a.more', join(dir, 'one-more'))];
  assert.deepEqual(shares(profile, extensions), { program: 10, gc: 20, self: 40, 'a.one': 240, 'a.more': 320 });
});

test('a frozen host blames the extension that keeps it busy, and nobody else', async t => {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), 'code-gpui-test-')));
  const folder = join(dir, 'logs'), root = join(dir, 'busy');
  mkdirSync(root);
  writeFileSync(join(root, 'index.cjs'),
    'exports.burn = ms => { const end = Date.now() + ms; let n = 0; while (Date.now() < end) n += Math.sqrt(n + 1); return n; };');
  const { burn } = createRequire(import.meta.url)(join(root, 'index.cjs'));
  globalThis.WATCHDOG = readFileSync(new URL('../src/watchdog.cjs', import.meta.url), 'utf8');
  const sent = [], logs = [], stuck = [];
  const profiler = createProfiler({
    extensions: [known('a.busy', root, { displayName: 'Busy' })], folder, send: event => sent.push(event),
    log: text => logs.push(text), stuck: (...item) => stuck.push(item), timing: { patience: 300, longest: 1000, step: 100 },
  });
  t.after(async () => {
    await profiler.dispose();
    rmSync(dir, { force: true, recursive: true });
  });
  const wait = async done => { for (let i = 0; i < 100 && !done(); i++) await sleep(50); assert.ok(done()); };
  profiler.watch();
  await sleep(800);
  assert.deepEqual(sent, []);
  burn(1200);
  await wait(() => sent.length === 2);
  const [profile, blamed] = sent;
  assert.ok(profile.file.startsWith(folder), profile.file);
  assert.ok(profile.shares['a.busy'] > 300_000, JSON.stringify(profile));
  assert.deepEqual([blamed.type, blamed.id, blamed.name], ['hostStuck', 'a.busy', 'Busy']);
  assert.ok(blamed.percent > 60 && blamed.took >= 500, JSON.stringify(blamed));
  assert.equal(stuck[0][0], 'a.busy');
  assert.match(logs[0], /^The extension host did not respond\. 'a\.busy' took \d+% of \d+ ms, saved PROFILE here:/);
  assert.ok(JSON.parse(readFileSync(profile.file, 'utf8')).nodes.length);
  // The host itself is not an extension.
  const end = Date.now() + 700;
  while (Date.now() < end) Math.sqrt(end);
  await sleep(800);
  assert.equal(sent.length, 2);
  assert.equal(readdirSync(folder).length, 1);
  // What the user recorded stays. While a debugger can stop the host, it may
  // stand still.
  await profiler.action({ op: 'start' });
  await profiler.action({ op: 'stop' });
  assert.deepEqual(sent.slice(2).map(event => event.state), ['running', 'none']);
  burn(900);
  await wait(() => sent.length === 5);
  assert.equal(sent[4].type, 'hostStuck');
  await profiler.action({ op: 'inspect' });
  burn(900);
  await sleep(500);
  await profiler.action({ op: 'closeInspector' });
  assert.deepEqual(sent.slice(5).map(event => event.type), ['hostInspector', 'hostInspector']);
});

test('a host that never returns ends soon after the app, and not before', async t => {
  const folder = realpathSync(mkdtempSync(join(tmpdir(), 'code-gpui-test-')));
  const file = name => new URL('../src/' + name, import.meta.url);
  const host = join(folder, 'host.mjs');
  writeFileSync(host, `import { readFileSync } from 'node:fs';
    import { createProfiler } from '${file('profiler.mjs')}';
    globalThis.WATCHDOG = readFileSync(new URL('${file('watchdog.cjs')}'), 'utf8');
    const profiler = createProfiler({ extensions: [], folder: ${JSON.stringify(folder)}, log() {}, timing: { step: 100 } });
    profiler.watch({ always: true, grace: 1500 });
    profiler.rest();
    setTimeout(() => { process.stdout.write('busy'); for (;;); }, 300);`);
  // Starts it, tells its number and ends when it is asked to. On Windows, Node
  // ends its children with it unless they are detached.
  const app = spawn(process.execPath, ['-e', `
    const host = require('node:child_process').spawn(process.execPath, [${JSON.stringify(host)}],
      { stdio: ['ignore', 'pipe', 'inherit'], detached: true, windowsHide: true });
    host.stdout.once('data', () => console.log(host.pid));
    process.stdin.resume().once('end', () => process.exit());`], { stdio: ['pipe', 'pipe', 'inherit'] });
  const pid = Number(String((await once(app.stdout, 'data'))[0]));
  const lives = () => { try { return process.kill(pid, 0); } catch { return false; } };
  t.after(async () => {
    if (lives()) process.kill(pid, 'SIGKILL');
    rmSync(folder, { force: true, recursive: true, maxRetries: 5, retryDelay: 100 });
  });
  await sleep(2500);
  assert.ok(lives());
  app.stdin.end();
  await once(app, 'exit');
  const from = performance.now();
  while (lives() && performance.now() - from < 15_000) await sleep(50);
  const took = performance.now() - from;
  assert.ok(took > 1000 && took < 15_000, `It ended after ${took} ms`);
});

test('the host records a profile, saves it, opens an address for a debugger and lists its extensions', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'busy', displayName: 'Busy One', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: './index.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'index.cjs'), `const v = require('vscode');
    exports.activate = context => context.subscriptions.push(v.commands.registerCommand('busy.run', () => {
      const end = Date.now() + 200;
      while (Date.now() < end) Math.sqrt(end);
      setTimeout(() => { throw new Error('late failure'); });
      Promise.reject(new Error('left behind'));
      v.window.showInformationMessage('done');
    }));`);
  const h = await launch(t, p, p.dir);
  h.send({ type: 'pulse', id: 7 });
  assert.equal((await h.next('pulse')).id, 7);
  h.send({ type: 'runtimeInfo' });
  const list = async done => {
    for (;;) {
      const { extensions } = await h.next('runtimeInfo');
      const found = extensions.find(e => e.id === 'local.busy');
      if (found && done(found)) return found;
    }
  };
  const first = await list(item => item.status === 'Active');
  assert.deepEqual([first.name, first.version, first.builtin, first.event, first.requester, first.startup, first.errors],
    ['Busy One', '1.0.0', false, '*', 'local.busy', true, 0]);
  assert.ok(Number.isInteger(first.load) && Number.isInteger(first.call));

  h.send({ type: 'hostProfile', op: 'start' });
  assert.equal((await h.next('hostProfile')).state, 'running');
  h.send({ type: 'command', id: 'busy.run', args: [] });
  assert.equal((await h.next('message')).text, 'done');
  assert.match((await h.next('error')).text, /^local\.busy: late failure/);
  // A rejected promise only counts, a second later.
  assert.match((await list(item => item.errors === 2)).lastError, /left behind/);
  assert.ok(!h.pendingTypes().includes('error'));
  h.send({ type: 'hostProfile', op: 'stop' });
  const { state, took, shares: totals } = await h.next('hostProfile');
  assert.ok(state === 'none' && took >= 200 && totals['local.busy'] > 100_000, JSON.stringify(totals));
  const path = join(p.dir, 'CPU.cpuprofile');
  h.send({ type: 'hostProfile', op: 'save', path });
  assert.equal((await h.next('hostProfile')).saved, path);
  assert.ok(JSON.parse(readFileSync(path, 'utf8')).samples.length);
  h.send({ type: 'hostProfile', op: 'save', path: join(p.dir, 'missing', 'CPU.cpuprofile') });
  assert.match((await h.next('hostProfile')).error, /ENOENT/);
  assert.ok(!existsSync(join(p.dir, 'missing')));

  h.send({ type: 'hostProfile', op: 'inspect' });
  assert.match((await h.next('hostInspector')).address, /^127\.0\.0\.1:\d+$/);
  h.send({ type: 'hostProfile', op: 'closeInspector' });
  assert.equal((await h.next('hostInspector')).address, undefined);
  await h.stop(/^Error: (late failure|left behind)$|\[?Error: (late failure|left behind)\]?.*$/gm);
});

test('own settings can be off for a while', async t => {
  const p = project(t);
  const data = join(p.dir, 'state');
  mkdirSync(data, { recursive: true });
  writeFileSync(join(data, 'settings.json'), '{"editor.tabSize":7}');
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'reader', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: './index.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'index.cjs'), `const v = require('vscode');
    exports.activate = () => v.window.showInformationMessage(String(v.workspace.getConfiguration('editor').get('tabSize')));`);
  const read = async env => {
    p.env = env;
    const h = await launch(t, p, p.dir);
    const value = (await h.next('message')).text;
    await h.stop();
    return value;
  };
  assert.equal(await read({}), '7');
  assert.equal(await read({ CODE_GPUI_PLAIN_SETTINGS: '1' }), '4');
});
