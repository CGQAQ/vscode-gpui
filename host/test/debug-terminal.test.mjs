import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';
import { test } from 'node:test';
import { project, launch } from './helpers.mjs';

async function setup(t, mode = '', settings) {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  if (settings) writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  const h = await launch(t, { ...p, env: { CODE_GPUI_TEST_DAP_CASE: mode } }, resolve('test/debug-terminal-fixture'));
  h.send({ type: 'defaultShell', name: 'bash', path: '/bin/bash', args: ['--norc'] });
  const action = action => h.send({ type: 'debug', action, file: p.path });
  const start = async another => {
    action('start', { browses: true });
    const picker = await h.next('pick');
    assert.equal(picker.items[0].label, 'Terminal');
    h.result(picker, 0);
    if (another) h.result(await h.next('pick'), 0);
  };
  await start();
  return { h, p, start,
    async terminal(op) {
      let event;
      do event = (await h.next('terminal')).event; while (event.op !== op);
      return event;
    },
    print: (id, text) => h.send({ type: 'terminal', id, op: 'shellOutput', data: Buffer.from(text).toString('base64') }),
    async stop() {
      action('stopAll');
      while ((await h.next('debug')).update.status !== 'idle') { /* drain */ }
    } };
}
const LINE = /^ \/usr\/bin\/env 'GPUI_DAP_LITERAL="value;\$HOME"' -u TERM_PROGRAM .*node\S* \S*probe\.cjs two\\ words "" \\"\\\$HOME\\"\\;echo\\ \\\$\\\(abc\\\) a\\\\b $/;

test('the line of a program goes into a shell, which stays and serves the next start', async t => {
  const { h, p, start, terminal, print, stop } = await setup(t);
  const open = await terminal('open');
  assert.deepEqual([open.name, open.icon, open.cwd, open.shell, open.args, open.env, open.custom, open.strict],
    ['Fixture', 'debug', p.root, '/bin/bash', ['--norc'], {}, false, false]);
  assert.equal((await terminal('show')).preserveFocus, true);
  h.send({ type: 'terminal', id: open.id, op: 'pid', pid: 1234 });
  // The shell gets the line once it waits for one.
  print(open.id, '$ ');
  const { text, id } = await terminal('input');
  assert.equal(id, open.id);
  assert.match(text.slice(0, -1), LINE);
  assert.equal(text.at(-1), '\r');
  assert.deepEqual(await h.message(), { capability: true, correlated: true, succeeded: true, body: { shellProcessId: 1234 } });
  await stop();

  // The same shell goes to the folder first, as somebody may have left it.
  await start();
  assert.equal((await terminal('show')).id, open.id);
  // Without shell integration nobody knows what is written there already.
  assert.equal((await terminal('input')).text, '\x03\r');
  const again = await terminal('input');
  assert.equal(again.id, open.id);
  assert.match(again.text, new RegExp('^ cd \\S*' + basename(p.root) + ' ;'));
  assert.equal((await h.message()).body.shellProcessId, 1234);
  assert.ok(!h.pendingTypes().includes('closeTerminal'));
  await stop();
  await h.stop();
});

test('a shell can be cleared before the next start', async t => {
  const { h, start, terminal, print, stop } = await setup(t, '', { 'debug.terminal.clearBeforeReusing': true });
  const { id } = await terminal('open');
  h.send({ type: 'terminal', id, op: 'pid', pid: 1234 });
  print(id, '$ ');
  assert.match((await terminal('input')).text, /probe/);
  await h.message();
  await stop();
  await start();
  assert.equal((await terminal('input')).text, '\x03\r');
  assert.equal((await terminal('input')).text, 'clear\r');
  assert.match((await terminal('input')).text, /^ cd .*probe/);
  await h.message();
  await stop();
  await h.stop();
});

test('two programs at once get two shells', { skip: process.platform !== 'win32' && 'the system knows the programs of a shell' }, async t => {
  const { h, start, terminal, print, stop } = await setup(t);
  const first = await terminal('open');
  h.send({ type: 'terminal', id: first.id, op: 'pid', pid: 1234 });
  print(first.id, '$ ');
  await h.message();
  await start(true);
  const question = await h.next('shellBusy');
  assert.equal(question.pid, 1234);
  h.result(question, true);
  const second = await terminal('open');
  assert.notEqual(second.id, first.id);
  h.send({ type: 'terminal', id: second.id, op: 'pid', pid: 1235 });
  print(second.id, '$ ');
  assert.equal((await h.message()).body.shellProcessId, 1235);
  await stop();
  await h.stop();
});

test('the shell for tasks also runs debugged programs, and may read their words', async t => {
  const { h, start, terminal, print, stop } = await setup(t, 'shell');
  const usual = await terminal('open');
  h.send({ type: 'terminal', id: usual.id, op: 'pid', pid: 6 });
  print(usual.id, '$ ');
  assert.match((await terminal('input')).text, / two words {2}"\$HOME";echo \$\(abc\) a\\b \r$/);
  await h.message();
  await stop();
  h.send({ type: 'defaultShell', name: 'bash', path: '/bin/bash', automation: { path: '/bin/sh', args: ['-e'] } });
  await start();
  const open = await terminal('open');
  assert.deepEqual([open.shell, open.args], ['/bin/sh', ['-e']]);
  h.send({ type: 'terminal', id: open.id, op: 'pid', pid: 7 });
  print(open.id, '$ ');
  assert.equal((await h.message()).body.shellProcessId, 7);
  await stop();
  await h.stop();
});

test('a terminal outside of the app starts by the window and has no process ID', async t => {
  const { h, p, start, stop } = await setup(t, 'external');
  const run = await h.next('debugOutside');
  assert.deepEqual(run.args.slice(2), ['two words', '', '"$HOME";echo $(abc)', 'a\\b']);
  assert.deepEqual([run.cwd, run.env], [p.root, { GPUI_DAP_LITERAL: '"value;$HOME"', TERM_PROGRAM: null }]);
  h.result(run, null);
  assert.deepEqual(await h.message(), { capability: true, correlated: true, succeeded: true, body: {} });
  await stop();
  await start();
  h.result(await h.next('debugOutside'), 'Could not start xterm.', false);
  const { succeeded, body, error } = await h.message();
  assert.deepEqual([succeeded, body, error], [false, undefined, 'Could not start xterm.']);
  await stop();
  await h.stop();
});

for (const mode of ['kind', 'invalid', 'nul']) {
  test('a request that makes no sense starts nothing: ' + mode, async t => {
    const { h, stop } = await setup(t, mode);
    const result = await h.message();
    assert.ok(result.correlated && !result.succeeded && !result.body && result.error);
    assert.ok(!h.pendingTypes().includes('terminal'));
    await stop();
    await h.stop();
  });
}
