import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const proposals = ['terminalDataWriteEvent', 'terminalExecuteCommandEvent'];

async function fixture(t, enabledApiProposals = []) {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'integration', publisher: 'test', version: '1.0.0', engines: { vscode: '^1.100.0' },
    main: './index.cjs', activationEvents: ['onCommand:integration.open'], enabledApiProposals,
  }));
  const activate = function () {
    const { window, commands } = require('vscode');
    const sessions = new Map(), streams = new Map(), requested = new Set(), ready = new Set();
    const emit = value => window.showInformationMessage(JSON.stringify(value));
    commands.registerCommand('integration.open', options => {
      sessions.set(options.name, window.createTerminal(options));
    });
    commands.registerCommand('integration.run', (name, line, args) => {
      requested.add(sessions.get(name).shellIntegration.executeCommand(line, args));
    });
    commands.registerCommand('integration.status', name => {
      emit({ ready: !!sessions.get(name).shellIntegration });
    });
    const events = [], subscriptions = new Map();
    commands.registerCommand('integration.listen', (slot, kind) => {
      const subscribe = kind === 'data' ? window.onDidWriteTerminalData : window.onDidExecuteTerminalCommand;
      try {
        subscriptions.set(slot, subscribe(({ terminal, ...event }) => {
          events.push({ slot, name: terminal.name, same: terminal === sessions.get(terminal.name), ...event });
        }));
      } catch (error) { emit({ blocked: error.message }); return; }
      emit({ listening: slot });
    });
    commands.registerCommand('integration.stop', slot => {
      subscriptions.get(slot).dispose();
      subscriptions.delete(slot);
      emit({ stopped: slot });
    });
    commands.registerCommand('integration.poll', () => emit(events.splice(0)));
    commands.registerCommand('integration.virtual', () => {
      const write = new (require('vscode').EventEmitter)();
      const pty = { onDidWrite: write.event, open() { write.fire('Hello from PTY'); }, close() {} };
      sessions.set('Virtual', window.createTerminal({ name: 'Virtual', pty }));
    });
    window.onDidChangeTerminalShellIntegration(({ terminal, shellIntegration }) => {
      if (!shellIntegration.cwd || ready.has(terminal)) return;
      ready.add(terminal);
      emit({ ready: terminal.name, cwd: shellIntegration.cwd.fsPath });
    });
    window.onDidStartTerminalShellExecution(({ terminal, execution }) => {
      streams.set(execution, (async () => {
        let output = '';
        for await (const text of execution.read()) output += text;
        return output;
      })());
      emit({ started: terminal.name, line: execution.commandLine.value, trusted: execution.commandLine.isTrusted,
        cwd: execution.cwd?.fsPath, requested: requested.has(execution) });
    });
    window.onDidEndTerminalShellExecution(async ({ terminal, execution, exitCode, shellIntegration }) => {
      const output = await streams.get(execution);
      emit({ ended: terminal.name, exitCode, output, cwd: shellIntegration.cwd?.fsPath, requested: requested.has(execution) });
      streams.delete(execution);
      requested.delete(execution);
    });
  };
  writeFileSync(join(p.dir, 'index.cjs'), 'exports.activate = ' + activate.toString());
  const h = await launch(t, p, p.dir);
  async function next(op) {
    const { event } = await h.next('terminal');
    assert.equal(event.op, op);
    return event;
  }
  const command = (id, ...args) => h.send({ type: 'command', id: 'integration.' + id, args });
  const open = (name, shellPath, options) => {
    command('open', { name, shellPath, env: { HOME: p.root, ZDOTDIR: p.root }, ...options });
    return next('open');
  };
  const write = (id, data) => h.send({ type: 'terminal', id, op: 'shellOutput', data: Buffer.from(data).toString('base64') });
  const listen = async (slot, kind) => {
    command('listen', slot, kind);
    assert.deepEqual(await h.message(), { listening: slot });
  };
  const stop = async slot => {
    command('stop', slot);
    assert.deepEqual(await h.message(), { stopped: slot });
  };
  const poll = () => { command('poll'); return h.message(); };
  return { ...p, h, next, command, open, write, listen, stop, poll };
}

test('Terminal data and executed command subscriptions remain gated by their proposals', async t => {
  const { h, open, command } = await fixture(t);
  await open('First', '/bin/cat');
  for (const [i, kind] of ['data', 'command'].entries()) {
    command('listen', i, kind);
    assert.match((await h.message()).blocked, new RegExp(proposals[i]));
  }
  await h.stop();
});

test('Terminal data follows the first and last listeners across open, new and custom PTYs', async t => {
  const { h, open, listen, stop, command, write, poll, next } = await fixture(t, proposals);
  const first = await open('First', '/bin/cat');
  assert.equal(first.dataEvents, undefined);
  const toggle = async (id, enabled) => assert.deepEqual(await next('dataEvents'), { op: 'dataEvents', id, enabled });
  await listen(1, 'data');
  await toggle(first.id, true);
  await listen(2, 'data');
  const second = await open('Second', '/bin/cat');
  assert.equal(second.dataEvents, true);
  const bytes = Buffer.from('💡');
  write(first.id, bytes.subarray(0, 2));
  write(second.id, '\x1b[31mred\x1b[0m');
  write(first.id, bytes.subarray(2));
  assert.deepEqual(await poll(), [
    ...[1, 2].map(slot => ({ slot, name: 'Second', same: true, data: '\x1b[31mred\x1b[0m' })),
    ...[1, 2].map(slot => ({ slot, name: 'First', same: true, data: '💡' })),
  ]);
  await stop(1);
  command('virtual');
  assert.equal((await next('open')).custom, true);
  assert.equal((await next('data')).text, 'Hello from PTY');
  assert.deepEqual(await poll(), [{ slot: 2, name: 'Virtual', same: true, data: 'Hello from PTY' }]);
  write(first.id, bytes.subarray(0, 2));
  await stop(2);
  await toggle(first.id, false);
  await toggle(second.id, false);
  write(first.id, 'unobserved');
  h.send({ type: 'terminal', id: second.id, op: 'exit', code: 0 });
  await next('close');
  await listen(3, 'data');
  await toggle(first.id, true);
  write(second.id, 'stale');
  write(first.id, 'fresh');
  assert.deepEqual(await poll(), [{ slot: 3, name: 'First', same: true, data: 'fresh' }]);
  await h.stop();
});

for (const shell of ['/bin/bash', '/bin/zsh']) {
  test('Live interactive shell hooks emit commands, output, directory and status in ' + shell,
    { skip: !existsSync(shell) }, async t => {
      const { h, root, open, write, command, next } = await fixture(t);
      const { id, integration, env } = await open('Live', shell);
      const target = join(root, 'sub dir');
      mkdirSync(target);
      const overrides = Object.fromEntries(Object.entries(integration.env).filter(([, value]) => value != null));
      // Bash's interactive line editor expects a TTY, but the fixture
      // exchanges bytes over a pipe. Keep the production startup scripts.
      const args = shell.endsWith('bash') ? ['--noediting', ...integration.args] : integration.args;
      const child = spawn(integration.shell, args, {
        cwd: root, env: { PATH: '/usr/bin:/bin', TERM: 'xterm-256color', ...env, ...overrides },
      });
      t.after(() => child.kill('SIGKILL'));
      child.stdout.on('data', data => write(id, data));
      child.stderr.resume();
      assert.deepEqual(await h.message(), { ready: 'Live', cwd: root });
      const line = "cd 'sub dir'; printf 'hello 🌐'; false";
      command('run', 'Live', line);
      const event = await next('input');
      assert.equal(event.text, line + '\r');
      child.stdin.write(event.text.replace(/\r/g, '\n'));
      assert.deepEqual(await h.message(), { started: 'Live', line, cwd: root, requested: true, trusted: true });
      assert.deepEqual(await h.message(), { ended: 'Live', exitCode: 1, output: 'hello 🌐', cwd: target, requested: true });
      command('run', 'Live', 'printf', ['second value']);
      child.stdin.write((await next('input')).text.replace(/\r/g, '\n'));
      assert.equal((await h.message()).cwd, target);
      assert.deepEqual(await h.message(), { ended: 'Live', exitCode: 0, output: 'second value', cwd: target, requested: true });
      h.send({ type: 'terminal', op: 'close', id });
      await next('close');
      const dir = integration.env.ZDOTDIR ?? dirname(integration.args[1]);
      assert.equal(existsSync(dir), false);
      await h.stop();
    });
}

const osc = text => '\x1b]633;' + text + '\x07';
const begin = (text, nonce) => osc('E;' + text + ';' + nonce) + osc('C');
const directory = (path, nonce) => osc('P;Cwd=' + path + ';' + nonce);

test('Terminal command events use the starting directory, plain output and signed prompt boundaries',
  { skip: process.platform === 'win32' }, async t => {
    const { h, open, root, write, listen, stop, poll, next } = await fixture(t, proposals);
    const { id, integration } = await open('Shell', '/bin/bash');
    const nonce = integration.env.VSCODE_NONCE;
    await listen(1, 'command');
    await listen(2, 'data');
    const before = directory(root, nonce), after = directory('/tmp', nonce);
    const line = 'printf hello && cd /tmp';
    const output = '\x1b[32mhello 🌎\x1b[0m\r\n';
    const start = before + begin(line, nonce);
    write(id, '\x1b]633;E;' + 'a'.repeat(65536));
    write(id, ';' + nonce + '\x07');
    const split = start.indexOf(nonce) + 5;
    write(id, start.slice(0, split));
    write(id, start.slice(split) + output + osc('D;7') + directory('/wrong', 'bad'));
    assert.deepEqual(await h.message(), { ready: 'Shell', cwd: root });
    assert.equal((await h.message()).started, 'Shell');
    const raw = await poll();
    assert.ok(raw.every(event => event.slot === 2 && event.name === 'Shell' && event.same));
    const data = raw.map(event => event.data).join('');
    assert.equal(data.includes(nonce), false);
    assert.equal(data.includes(output), true);
    await stop(2);
    write(id, osc('D;7') + after);
    assert.deepEqual(await h.message(), { ended: 'Shell', exitCode: 7, output, cwd: '/tmp', requested: false });
    assert.deepEqual(await poll(), [{
      slot: 1, name: 'Shell', same: true, commandLine: line, cwd: root, exitCode: 7, output: 'hello 🌎\n',
    }]);
    await stop(1);
    write(id, begin('true', nonce) + osc('D;0') + after);
    assert.equal((await h.message()).started, 'Shell');
    assert.equal((await h.message()).ended, 'Shell');
    assert.deepEqual(await poll(), []);
    await listen(3, 'command');
    const fresh = await open('Next', '/bin/bash');
    const token = fresh.integration.env.VSCODE_NONCE;
    const cwd = directory(root, token);
    write(fresh.id, cwd + begin('true', token) + osc('D;0') + cwd + begin('exit', token));
    assert.equal((await h.message()).ready, 'Next');
    assert.equal((await h.message()).started, 'Next');
    assert.equal((await h.message()).ended, 'Next');
    assert.equal((await h.message()).started, 'Next');
    h.send({ type: 'terminal', id: fresh.id, op: 'exit', code: 0 });
    await next('close');
    assert.equal((await h.message()).ended, 'Next');
    assert.deepEqual(await poll(), [{
      slot: 3, name: 'Next', same: true, commandLine: 'true', cwd: root, exitCode: 0,
    }]);
    await h.stop();
  });

test('Only authenticated boundaries affect each shell, and only exact API requests are trusted',
  { skip: process.platform === 'win32' }, async t => {
    const { h, root, open, write, command, next } = await fixture(t);
    const one = await open('One', '/bin/bash');
    const two = await open('Two', '/bin/bash');
    const nonce = one.integration.env.VSCODE_NONCE;
    write(two.id, directory('/fake', nonce) + begin('echo forged', nonce) + osc('D;0'));
    command('status', 'Two');
    assert.deepEqual(await h.message(), { ready: false });
    const input = directory(root, nonce) + 'ignored prompt' + begin('echo user', nonce) + '漢字🌐';
    for (const byte of Buffer.from(input)) write(one.id, [byte]);
    assert.deepEqual(await h.message(), { ready: 'One', cwd: root });
    assert.deepEqual(await h.message(), {
      started: 'One', line: 'echo user', trusted: false, cwd: root, requested: false,
    });
    command('run', 'One', 'echo after');
    write(one.id, osc('D;0') + directory('/forged', 'invalid') + 'still running');
    command('status', 'One');
    assert.deepEqual(await h.message(), { ready: true });
    write(one.id, osc('D;7') + directory(root, nonce));
    assert.deepEqual(await h.message(), {
      ended: 'One', exitCode: 7, output: '漢字🌐still running', cwd: root, requested: false,
    });
    const sent = await next('input');
    assert.equal(sent.id, one.id);
    assert.equal(sent.text, 'echo after\r');
    write(one.id, begin('echo after', nonce) + 'final');
    assert.equal((await h.message()).requested, true);
    h.send({ type: 'terminal', id: one.id, op: 'exit', code: 19 });
    assert.deepEqual(await h.message(), {
      ended: 'One', exitCode: 19, output: 'final', cwd: root, requested: true,
    });
    await next('close');
    assert.equal(existsSync(one.integration.args[1]), false);
    assert.equal(existsSync(two.integration.args[1]), true);
    await h.stop();
    assert.equal(existsSync(two.integration.args[1]), false);
  });

test('Scripted, strict and unrelated process terminals stay outside shell integration', async t => {
  const { h, open, command, write } = await fixture(t);
  for (const [name, path, args] of [
    ['Script', '/bin/bash', { shellArgs: ['-c', 'printf hello'] }],
    ['Strict', '/bin/bash', { strictEnv: true }],
    ['Program', '/tmp/bash', {}],
  ]) {
    const { id, integration } = await open(name, path, args);
    assert.equal(integration, undefined);
    write(id, directory('/untrusted', 'fake'));
    command('status', name);
    assert.deepEqual(await h.message(), { ready: false });
  }
  await h.stop();
});

test('A single PTY read may contain multiple complete shell executions', { skip: process.platform === 'win32' }, async t => {
  const { h, root, open, write } = await fixture(t);
  const { id, integration } = await open('Batch', '/bin/bash');
  const nonce = integration.env.VSCODE_NONCE;
  const cwd = directory(root, nonce);
  const commands = ['first', 'second'];
  write(id, cwd + commands.map((line, i) => begin(line, nonce) + line + osc('D;' + i) + cwd).join('prompt'));
  assert.equal((await h.message()).ready, 'Batch');
  for (const [i, line] of commands.entries()) {
    assert.equal((await h.message()).line, line);
    assert.deepEqual(await h.message(), { ended: 'Batch', output: line, exitCode: i, cwd: root, requested: false });
  }
  await h.stop();
});
