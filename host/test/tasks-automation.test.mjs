import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const os = { win32: 'windows', darwin: 'osx' }[process.platform] ?? 'linux';
const key = 'terminal.integrated.automationProfile.' + os;

async function review(t, own, workspace, tasks) {
  const p = project(t);
  mkdirSync(join(p.dir, 'state'));
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.dir, 'state/settings.json'), JSON.stringify({ [key]: own }));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify({ [key]: workspace }));
  writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({ version: '2.0.0', tasks }));
  const h = await launch(t, p);
  h.send({ type: 'task', op: 'pick' });
  const found = [];
  for (let at = 0; at < tasks.length; at++) {
    if (at) h.send({ type: 'task', op: 'pick' });
    h.result(await h.next('pick'), at);
    const ask = await h.next('taskConfirm');
    found.push({ command: ask.command, environment: ask.environment });
    h.result(ask, false);
  }
  await h.stop();
  return found;
}

const task = (label, options) => ({ label, type: 'shell', command: 'echo hello', options });

test('tasks run in the automation profile of the person', async t => {
  const own = { path: '${env:SHELL_DIR}/tool/sh', args: ['--quiet'], env: { FROM: 'profile', BOTH: 'profile' } };
  const [plain, chosen] = await review(t, own, { path: '/wrong' }, [
    task('a', { env: { BOTH: 'task' } }), task('b', { shell: { executable: 'bash', args: ['-lc'] } }),
  ]);
  assert.deepEqual(plain, { command: ['/tool/sh', '--quiet', '-c', 'echo hello'], environment: ['FROM', 'BOTH'] });
  assert.deepEqual(chosen, { command: ['bash', '-lc', 'echo hello'], environment: [] });
});

test('each kind of shell gets its own flags', async t => {
  const flags = async path => (await review(t, { path }, null, [task('a')]))[0].command;
  assert.deepEqual(await flags('/x/cmd.exe'), ['/x/cmd.exe', '/d', '/c', 'echo hello']);
  assert.deepEqual(await flags('/x/pwsh'), ['/x/pwsh', '-Command', 'echo hello']);
});

test('a profile without a path changes nothing', async t => {
  const usual = process.platform === 'win32'
    ? ['powershell.exe', '-NoProfile', '-NonInteractive', '-Command'] : [process.env.SHELL || '/bin/sh', '-c'];
  const [found] = await review(t, { args: ['--wrong'] }, null, [task('a')]);
  assert.deepEqual(found, { command: [...usual, 'echo hello'], environment: [] });
});
