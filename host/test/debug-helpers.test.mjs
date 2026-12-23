import assert from 'node:assert/strict';
import { once } from 'node:events';
import { mkdirSync, writeFileSync } from 'node:fs';
import { connect } from 'node:net';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function debug(t, serverReadyAction) {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/launch.json'), JSON.stringify({
    configurations: [
      { name: 'Server', type: 'threaded', request: 'launch', serverReadyAction },
      { name: 'Page', type: 'threaded', request: 'launch' },
    ],
  }));
  p.env = { CODE_GPUI_BUILTIN_EXTENSIONS: 'debug-server-ready' };
  const h = await launch(t, p, resolve('test/thread-debug'));
  const until = async matches => {
    for (;;) {
      const { update } = await h.next('debug');
      if (matches(update)) return update;
    }
  };
  h.send({ type: 'debug', action: 'start' });
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(item => item.label), ['Server', 'Page']);
  h.result(pick, 0);
  await until(update => update.kind === 'state' && update.status === 'running');
  return { h, until, print: output => h.send({ type: 'command', id: 'threaded.event', args: ['output', { category: 'stdout', output }] }) };
}

test('a page opens once when a debugged server says that it is ready', async t => {
  const { h, print } = await debug(t, { pattern: 'listening on port ([0-9]+)', uriFormat: 'http://localhost:%s/start' });
  print('starting\n');
  print('listening on port 4123\n');
  const page = await h.next('openExternal');
  assert.equal(page.url, 'http://localhost:4123/start');
  h.result(page, true);
  print('listening on port 4124\n');
  print('done\n');
  await h.stop();
});

test('another configuration starts when a debugged server is ready', async t => {
  const { h, until, print } = await debug(t, { pattern: 'ready', action: 'startDebugging', name: 'Page' });
  print('ready\n');
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(item => item.label), ['Page']);
  h.result(pick, 0);
  await until(update => update.kind === 'state' && update.status === 'running');
  await h.stop();
});

test('the page of a server can open in a tab, and other addresses without a certificate stay closed', async t => {
  const local = await debug(t, { action: 'openIntegratedBrowser' });
  local.print('Now listening on: http://127.0.0.1:4123/\n');
  const tab = await local.h.next('browserTab');
  assert.deepEqual([tab.op, tab.url], ['open', 'http://127.0.0.1:4123/']);
  local.h.result(tab, undefined, false);
  await local.h.stop();

  const other = await debug(t, { pattern: 'listening on (.*)', uriFormat: '%s' });
  other.print('listening on http://example.com/\n');
  other.print('done\n');
  await other.until(update => update.kind === 'output' && update.text.includes('done'));
  assert.ok(!other.h.pendingTypes().includes('openExternal'));
  await other.h.stop();
});

function scriptDebugger(dir) {
  writeFileSync(join(dir, 'package.json'), JSON.stringify({
    name: 'js-debug', publisher: 'ms-vscode', version: '1.0.0', engines: { vscode: '^1.100.0' }, main: './index.cjs',
    contributes: { configuration: { properties: { 'debug.javascript.autoAttachFilter': { type: 'string', default: 'disabled' } } } },
    activationEvents: ['onCommand:extension.js-debug.setAutoAttachVariables', 'onCommand:extension.js-debug.autoAttachToProcess'],
  }));
  const pipe = process.platform === 'win32' ? `\\\\.\\pipe\\gpui-attach-${process.pid}` : join(dir, 'attach.sock');
  writeFileSync(join(dir, 'index.cjs'), `const v = require('vscode');
    exports.activate = () => {
      v.commands.registerCommand('extension.js-debug.setAutoAttachVariables', () => ({ ipcAddress: ${JSON.stringify(pipe)} }));
      v.commands.registerCommand('extension.js-debug.clearAutoAttachVariables', () => {});
      v.commands.registerCommand('extension.js-debug.autoAttachToProcess', info => v.window.showInformationMessage(JSON.stringify(info)));
    };`);
  return pipe;
}

test('Auto Attach works with the debugger for scripts, and is left out without it', async t => {
  const p = project(t), dir = join(p.dir, 'js-debug');
  mkdirSync(dir);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify({ 'debug.javascript.autoAttachFilter': 'always' }));
  const pipe = scriptDebugger(dir);
  p.env = { CODE_GPUI_BUILTIN_EXTENSIONS: 'debug-auto-launch' };
  const h = await launch(t, p, dir);
  assert.ok(h.ready.builtinCommands.some(({ id, title }) => id === 'extension.node-debug.toggleAutoAttach' && title === 'Debug: Toggle Auto Attach'));
  for (;;) {
    const event = await h.next('status');
    if (JSON.stringify(event).includes('Auto Attach: Always')) break;
  }
  const socket = connect(pipe);
  await once(socket, 'connect');
  socket.write('{"pid":7}\0');
  assert.deepEqual(await h.message(), { pid: 7 });
  assert.equal((await once(socket, 'data'))[0][0], 0);
  socket.destroy();
  await h.stop();

  p.env.CODE_GPUI_DISABLED_EXTENSIONS = '["ms-vscode.js-debug"]';
  for (const roots of [[], [dir]]) {
    const other = await launch(t, p, ...roots);
    assert.deepEqual(other.ready.builtins, []);
    await other.stop();
  }
});
