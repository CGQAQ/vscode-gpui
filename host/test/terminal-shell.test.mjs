import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function fixture(t) {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'integration', publisher: 'test', version: '1.0.0', engines: { vscode: '^1.100.0' },
    main: './index.cjs', activationEvents: ['onCommand:integration.open'],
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
  return { ...p, h, next, command, open, write };
}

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
