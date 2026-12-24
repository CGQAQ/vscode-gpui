import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { existsSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const windows = process.platform === 'win32';
const bash = windows ? 'C:\\Program Files\\Git\\usr\\bin\\bash.exe' : '/bin/bash';
const osc = text => '\x1b]633;' + text + '\x07';
const line = 'printf "Result %s" 42';

async function fixture(t) {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'launcher', publisher: 'test', version: '1.0.0', engines: { vscode: '^1.100.0' },
    main: './index.cjs', activationEvents: ['onCommand:launch'],
  }));
  writeFileSync(join(p.dir, 'index.cjs'), `
    const { commands, window, extensions } = require('vscode');
    exports.activate = () => {
      commands.registerCommand('launch', () => { window.createTerminal({ shellPath: '/bin/bash' }); });
      commands.registerCommand('check', () => window.showInformationMessage(
        JSON.stringify({ active: extensions.getExtension('test.terminal-fixes').isActive })));
    };`);
  const h = await launch(t, p, p.dir, 'test/terminal-fixes-fixture');
  const next = async op => {
    for (;;) {
      const { event } = await h.next('terminal');
      // How much of the output comes here is no matter for these tests.
      if (event.op === 'dataEvents') continue;
      assert.equal(event.op, op);
      return event;
    }
  };
  const open = async () => {
    h.command('launch');
    const { id, secret: nonce } = await next('open');
    const cwd = osc('P;Cwd=' + p.root + ';' + nonce);
    const send = (op, args = {}) => h.send({ type: 'terminal', id, op, ...args });
    const write = text => send('shellOutput', { data: Buffer.from(text).toString('base64') });
    send('pid', { pid: 5, shell: 'bash', integrated: true });
    send('select');
    write(cwd);
    return {
      id, send, write, cwd, nonce,
      execute(command = line, output = 'Result 42\r\n', code = 0) {
        write(osc('E;' + command + ';' + nonce) + osc('C') + output + osc('D;' + code) + cwd);
      },
      async pick(session) {
        send('showQuickFixes', { session });
        return h.next('pick');
      },
    };
  };
  const fixes = async () => (await next('quickFixes')).session;
  return { h, next, open, fixes };
}

test('signed terminal quick fixes activate lazily, preserve captures and require explicit choices', async t => {
  const { h, next, open, fixes } = await fixture(t);
  const a = await open();
  a.execute('other', 'Result 42');
  a.write(osc('E;' + line + ';' + a.nonce) + osc('C') + 'Result 42');
  a.send('shellInput');
  a.write(osc('D;0') + a.cwd);
  a.execute(line, 'wrong output');
  a.execute(line, 'Result 42', 1);
  a.execute(line, 'one\ntwo\nResult 42');
  a.write(osc('E;' + line + ';fake') + osc('C') + 'Result 42' + osc('D;0') + a.cwd);
  h.command('check');
  assert.deepEqual(await h.message(), { active: false });
  a.write(osc('E;' + line + ';' + a.nonce) + osc('C') + '\x1b[3');
  a.write('1mResult 42\x1b[0m\r\n' + osc('D;0') + a.cwd);
  const session = await fixes();
  assert.ok(session > 0);
  a.send('showQuickFixes', { session: session + 1 });
  const pick = await a.pick(session);
  assert.deepEqual(pick.items.map(item => item.label), [
    'Explain result 42', 'Insert: echo inserted-42', 'Run: echo run-42', 'Open: https://example.invalid/result/42',
  ]);
  h.result(pick, 0);
  assert.deepEqual(await h.message(), { same: true, value: '42', number: '42' });
  h.command('workbench.action.terminal.showQuickFixes');
  h.result(await h.next('pick'), 3);
  const url = await h.next('openExternal');
  assert.equal(url.url, 'https://example.invalid/result/42');
  h.result(url, null, false);
  h.result(await a.pick(session), 2);
  const review = await h.next('modalMessage');
  assert.equal(review.detail, 'echo run-42');
  assert.deepEqual(review.buttons, [{ label: 'Run', handle: 1, isCloseAffordance: false }]);
  h.result(review, null, false);
  h.result(await a.pick(session), 2);
  h.result(await h.next('modalMessage'), 1);
  assert.deepEqual(await next('quickFixInput'), { id: a.id, op: 'quickFixInput', session, text: 'echo run-42', run: true });
  assert.equal(await fixes(), null);
  a.execute('fail test', Array.from({ length: 40000 }, (_, i) => 'row' + i).join('\n') + '\nlast: symptom\nignored\n', 2);
  const bottom = await a.pick(await fixes());
  assert.equal(bottom.items[0].label, 'Insert: echo test-40-row39961-symptom');
  assert.equal(bottom.items[0].description, 'Explain · test.terminal-fixes');
  h.result(bottom, 0);
  assert.equal((await next('quickFixInput')).run, false);
  assert.equal(await fixes(), null);
  await h.stop();
});

test('quick fix command stores are per shell and stale input, disposal and provider calls are cancelled', async t => {
  const { h, open, fixes, next } = await fixture(t);
  const a = await open();
  a.execute();
  const first = await fixes();
  const b = await open();
  b.execute('printf 0', 'Result 0');
  assert.deepEqual(await h.message(), { waiting: true });
  b.execute();
  assert.deepEqual(await h.message(), { cancelled: true });
  const second = await fixes();
  a.send('select');
  h.result(await a.pick(first), 0);
  assert.deepEqual(await h.message(), { same: true, value: '42', number: '42' });
  const stale = await a.pick(first);
  a.send('shellInput');
  assert.equal((await h.next('dismissPick')).requestId, stale.requestId);
  assert.equal(await fixes(), null);
  h.result(stale, 1);
  b.send('select');
  const switched = await b.pick(second);
  a.send('select');
  assert.equal((await h.next('dismissPick')).requestId, switched.requestId);
  h.result(switched, 1);
  b.send('select');
  h.result(await b.pick(second), 2);
  const prompt = await h.next('modalMessage');
  h.command('fix.dispose');
  assert.equal(await fixes(), null);
  h.result(prompt, 1);
  h.command('fix.register');
  assert.deepEqual(await h.message(), { registered: true });
  b.execute();
  assert.ok(await fixes());
  b.send('close');
  assert.equal((await next('close')).id, b.id);
  await h.stop();
});

test('the desktop fixture offers fixes after an actual integrated Bash execution',
  { skip: !existsSync(bash) }, async t => {
    const p = project(t);
    const h = await launch(t, p, 'test/terminal-fixture', 'test/terminal-fixes-fixture');
    const next = async op => {
      for (;;) {
        const { event } = await h.next('terminal');
        // How much of the output comes here is no matter for these tests.
        if (event.op === 'dataEvents') continue;
        assert.equal(event.op, op);
        return event;
      }
    };
    h.command('fixture.integrated');
    const { id, secret } = await next('open');
    await next('show');
    h.send({ type: 'terminal', id, op: 'pid', pid: 5, shell: 'bash', integrated: true });
    h.send({ type: 'terminal', op: 'select', id });
    const script = resolve('dist/terminal/shellIntegration-bash.sh');
    const child = spawn(bash, ['--noediting', '--init-file', script, '-i'], { cwd: p.root, env: {
      PATH: windows ? process.env.PATH : '/usr/bin:/bin', TERM: 'xterm-256color', HOME: p.root, HISTFILE: join(p.root, 'history'),
      VSCODE_INJECTION: '1', VSCODE_STABLE: '1', VSCODE_NONCE: secret,
    } });
    t.after(() => child.kill('SIGKILL'));
    child.stdout.on('data', data => h.send({ type: 'terminal', op: 'shellOutput', id, data: data.toString('base64') }));
    child.stderr.resume();
    const input = await next('input');
    assert.equal(input.text, 'printf "Result %s\\n" 42');
    child.stdin.write(input.text + '\n');
    assert.deepEqual(await h.message(), { opened: 'Integration' });
    assert.equal((await h.message()).integrated, true);
    const { session } = await next('quickFixes');
    h.send({ type: 'terminal', op: 'showQuickFixes', id, session });
    const pick = await h.next('pick');
    assert.equal(pick.items[1].label, 'Insert: echo inserted-42');
    h.result(pick, 1);
    assert.equal((await next('quickFixInput')).run, false);
    assert.equal((await next('quickFixes')).session, null);
    h.command('fixture.dispose');
    await next('close');
    await h.stop();
  });
