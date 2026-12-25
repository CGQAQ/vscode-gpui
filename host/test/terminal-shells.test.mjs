import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { fsPath, launch, project } from './helpers.mjs';

function extension(dir, name, activate, activationEvents) {
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, 'package.json'), JSON.stringify({
    name, publisher: 'local', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: './index.cjs', activationEvents,
  }));
  writeFileSync(join(dir, 'index.cjs'), 'exports.activate = ' + activate.toString());
}

function watcher() {
  const { window, commands } = require('vscode');
  const tell = (what, more) => window.showInformationMessage(JSON.stringify([what, more]));
  const of = name => window.terminals.find(terminal => terminal.name === name);
  window.onDidOpenTerminal(({ name, creationOptions }) => tell('open', [name, creationOptions]));
  window.onDidCloseTerminal(({ name, exitStatus }) => tell('close', [name, exitStatus.code ?? null, exitStatus.reason]));
  window.onDidChangeActiveTerminal(terminal => tell('active', terminal?.name ?? null));
  window.onDidChangeTerminalState(({ name, state }) => tell('state', [name, state.shell, state.isInteractedWith]));
  window.onDidChangeTerminalShellIntegration(({ terminal, shellIntegration: { cwd } }) => { if (cwd) tell('ready', terminal.name); });
  window.onDidEndTerminalShellExecution(({ terminal, execution, exitCode }) =>
    tell('ended', [terminal.name, execution.commandLine.value, exitCode]));
  commands.registerCommand('watch.names', async () => tell('names', await Promise.all(window.terminals.map(async terminal =>
    [terminal.name, await terminal.processId, terminal.dimensions?.columns, terminal.selection ?? null]))));
  commands.registerCommand('watch.do', (name, action, ...args) => of(name)[action](...args));
  commands.registerCommand('watch.run', (name, line) => { of(name).shellIntegration.executeCommand(line); });
  commands.registerCommand('watch.variables', name => tell('variables', of(name).shellIntegration?.env ?? null));
  commands.registerCommand('watch.read', () => window.onDidStartTerminalShellExecution(async ({ execution }) => {
    let all = '';
    for await (const part of execution.read()) all += part;
    tell('read', all);
  }));
  commands.registerCommand('watch.open', options => {
    if (options.picture) options.iconPath = require('vscode').Uri.file(options.picture);
    options.location = options.parent ? { parentTerminal: of(options.parent) } : undefined;
    window.createTerminal(options);
  });
}

function asleep() { void require('vscode').window.showInformationMessage('"awake"'); }

async function start(t, ...others) {
  const p = project(t);
  extension(join(p.dir, 'watch'), 'watch', watcher, ['*']);
  const h = await launch(t, p, join(p.dir, 'watch'), ...others.map(([name, event]) => {
    extension(join(p.dir, name), name, asleep, [event]);
    return join(p.dir, name);
  }));
  while ((await h.next('extensionRuntime')).status !== 'Active');
  const send = (op, id, more) => h.send({ type: 'terminal', op, id, own: true, ...more });
  const act = (id, ...args) => h.send({ type: 'command', id: 'watch.' + id, args });
  const open = (id, more) => send('shellOpened', id, { name: 'shell' + id, path: '/bin/shell', args: ['-l'], cwd: null,
    shell: 'bash', pid: id * 10, secret: 'secret' + id, rows: 20, columns: 80, ...more });
  const write = (id, text) => send('shellOutput', id, { data: Buffer.from(text).toString('base64') });
  const next = async op => {
    const { event } = await h.next('terminal');
    assert.deepEqual([event.op, event.own], [op, true]);
    return event;
  };
  const opened = [['open', ['shell7', { shellPath: '/bin/shell', shellArgs: ['-l'] }]], ['state', ['shell7', 'bash', false]]];
  return { p, h, send, act, open, write, next, opened };
}

test('extensions see the shells that someone opens, and what happens in them', async t => {
  const { h, send, act, open, next, opened } = await start(t, ['any', 'onTerminal:*'], ['some', 'onTerminal:bash'], ['none', 'onTerminal:fish']);
  open(7);
  const seen = [];
  while (seen.length < 4) seen.push(await h.message());
  assert.equal(seen.filter(text => text === 'awake').length, 2);
  assert.deepEqual(seen.filter(text => text !== 'awake'), opened);
  // A greeting of the workbench tells the same again.
  open(7);
  send('select', 7);
  assert.deepEqual(await h.message(), ['active', 'shell7']);
  send('selection', 7, { text: 'chosen' });
  send('resize', 7, { rows: 30, columns: 100, room: { rows: 30, columns: 100 } });
  send('title', 7, { title: 'renamed' });
  act('names');
  assert.deepEqual(await h.message(), ['names', [['renamed', 70, 100, 'chosen']]]);
  send('selection', 7, { text: null });
  act('names');
  assert.deepEqual((await h.message())[1][0].at(-1), null);
  send('shellInput', 7);
  assert.deepEqual(await h.message(), ['state', ['renamed', 'bash', true]]);
  send('shellInput', 7);
  act('do', 'renamed', 'sendText', 'one\ntwo');
  assert.equal((await next('input')).text, 'one\rtwo\r');
  act('do', 'renamed', 'sendText', 'one\r\n', true);
  assert.equal((await next('input')).text, 'one\r');
  act('do', 'renamed', 'sendText', 'half', false);
  assert.equal((await next('input')).text, 'half');
  act('do', 'renamed', 'show', true);
  assert.deepEqual(await next('show'), { op: 'show', id: 7, own: true, preserveFocus: true });
  act('do', 'renamed', 'hide');
  await next('hide');
  h.send({ type: 'terminal', op: 'select', id: null });
  assert.deepEqual(await h.message(), ['active', null]);
  send('exit', 7, { code: 3 });
  send('close', 7);
  assert.deepEqual(await h.message(), ['close', ['renamed', 3, 2]]);
  open(8);
  await h.message();
  await h.message();
  // Text of an extension counts like a key of the user.
  act('do', 'shell8', 'sendText', 'hi');
  assert.equal((await next('input')).text, 'hi\r');
  assert.deepEqual(await h.message(), ['state', ['shell8', 'bash', true]]);
  send('close', 8);
  assert.deepEqual(await h.message(), ['close', ['shell8', null, 3]]);
  open(9);
  await h.message();
  await h.message();
  act('do', 'shell9', 'dispose');
  assert.equal((await next('close')).id, 9);
  assert.deepEqual(await h.message(), ['close', ['shell9', null, 4]]);
  // The answer of the workbench comes late.
  send('close', 9);
  act('names');
  assert.deepEqual(await h.message(), ['names', []]);
  await h.stop();
});

test('commands in a shell that someone opened are heard, and their output only when somebody reads', async t => {
  const { p, h, act, open, write, next } = await start(t, ['ready', 'onTerminalShellIntegration:*']);
  const osc = text => '\x1b]633;' + text + '\x07';
  const cwd = osc('P;Cwd=' + p.root + ';secret7');
  const run = (line, output) => write(7, osc('E;' + line + ';secret7') + osc('C') + output + osc('D;0') + cwd);
  open(7);
  await h.message();
  await h.message();
  write(7, cwd);
  assert.deepEqual([await h.message(), await h.message()].sort(), ['awake', ['ready', 'shell7']]);
  run('ls', '');
  assert.deepEqual(await h.message(), ['ended', ['shell7', 'ls', 0]]);
  assert.ok(!h.pendingTypes().includes('terminal'));
  act('read');
  assert.equal((await next('dataEvents')).enabled, true);
  run('ls', 'files');
  assert.deepEqual([await h.message(), await h.message()].sort(), [['ended', ['shell7', 'ls', 0]], ['read', 'files']]);
  act('run', 'shell7', 'echo hi');
  const { text, run: runs } = await next('input');
  assert.deepEqual([text, runs], ['echo hi', true]);
  assert.deepEqual(await h.message(), ['state', ['shell7', 'bash', true]]);
  // The shell starts again with another secret, so the old one is no use.
  open(7, { pid: 71, secret: 'other', env: { HOME: '/me' } });
  assert.equal((await next('dataEvents')).enabled, false);
  run('ls', 'files');
  act('names');
  assert.deepEqual(await h.message(), ['names', [['shell7', 71, 80, null]]]);
  // The workbench heard about variables before.
  write(7, osc('P;Cwd=' + p.dir + ';other'));
  // The shell tells again, then come its variables and its folder.
  for (let i = 0; i < 3; i++) assert.deepEqual(await h.message(), ['ready', 'shell7']);
  act('variables', 'shell7');
  assert.deepEqual((await h.message()).at(-1), { isTrusted: true, value: { HOME: '/me' } });
  await h.stop();
});

test('a terminal can be hidden, have a picture, and stand beside a shell', async t => {
  const { h, act, open } = await start(t);
  open(7);
  await h.message();
  await h.message();
  const next = async () => (await h.next('terminal')).event;
  act('open', { name: 'secret', hideFromUser: true });
  assert.equal((await next()).hidden, true);
  const picture = fileURLToPath(new URL('shells-fixture/icon.svg', import.meta.url));
  act('open', { name: 'beside', parent: 'shell7', picture });
  const beside = await next();
  assert.deepEqual([beside.parentId, beside.parentOwn, beside.hidden], [7, true, undefined]);
  assert.deepEqual(beside.picture, [fsPath(picture), fsPath(picture)]);
  await h.stop();
});
