import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const os = { win32: 'windows', darwin: 'osx' }[process.platform] ?? 'linux';
const key = 'terminal.integrated.automationProfile.' + os;

async function review(t, own, workspace, tasks, usual) {
  const p = project(t);
  mkdirSync(join(p.dir, 'state'));
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.dir, 'state/settings.json'), JSON.stringify({ [key]: own }));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify({ [key]: workspace }));
  writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({ version: '2.0.0', tasks }));
  const h = await launch(t, p);
  if (usual) h.send({ type: 'defaultShell', name: 'Mine', ...usual });
  h.send({ type: 'task', op: 'pick' });
  const found = [];
  for (let at = 0; at < tasks.length; at++) {
    if (at) h.send({ type: 'task', op: 'pick' });
    await h.take(tasks[at].label);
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

test('without one, tasks run in the shell of new terminals', async t => {
  const zsh = { path: '/x/zsh', args: ['-l'], env: { FROM: 'profile' } };
  const more = [task('a'), task('b', { shell: { args: ['-x'] } }), task('c', { shell: { args: ['-x', '-c'] } }),
    task('d', { shell: { executable: 'bash' } }), { label: 'e', type: 'process', command: 'tool' }];
  const found = await review(t, null, null, more, zsh);
  assert.deepEqual(found.slice(0, 3).map(({ environment }) => environment), [['FROM'], ['FROM'], ['FROM']]);
  assert.deepEqual(found.map(({ command }) => command), [
    ['/x/zsh', '-l', '-c', 'echo hello'], ['/x/zsh', '-x', '-c', 'echo hello'], ['/x/zsh', '-x', '-c', 'echo hello'],
    ['bash', '-c', 'echo hello'], ['tool'],
  ]);
  assert.deepEqual(found.slice(3).map(({ environment }) => environment), [[], []]);
  const flags = async (path, args) => (await review(t, null, null, [task('a')], { path, args, env: null }))[0].command.slice(1, -1);
  assert.deepEqual(await flags('/x/pwsh', ['-NoLogo']), ['-NoLogo', '-Command']);
  assert.deepEqual(await flags('/x/wsl.exe', ['-d', 'Ubuntu']), ['-d', 'Ubuntu', '-e', 'sh', '-c']);
  // The one for tasks comes first.
  const [first] = await review(t, { path: '/x/bash' }, null, [task('a')], zsh);
  assert.deepEqual(first, { command: ['/x/bash', '-c', 'echo hello'], environment: [] });
});

test('the Command Prompt has no folder in the network', { skip: process.platform !== 'win32' }, async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  const there = { ...task('there', { cwd: '\\\\nowhere\\share' }) };
  writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({ version: '2.0.0', tasks: [there] }));
  const h = await launch(t, p);
  h.send({ type: 'defaultShell', path: 'C:\\Windows\\System32\\cmd.exe', args: [] });
  h.send({ type: 'task', op: 'pick' });
  await h.take('there');
  assert.match((await h.next('error')).text, /Can't execute a shell command on an UNC drive using cmd\.exe/);
  await h.stop(/Error: Can't execute a shell command/);
});

test('a profile without a path changes nothing', async t => {
  const usual = process.platform === 'win32'
    ? ['powershell.exe', '-NoProfile', '-NonInteractive', '-Command'] : [process.env.SHELL || '/bin/sh', '-c'];
  const [found] = await review(t, { args: ['--wrong'] }, null, [task('a')]);
  assert.deepEqual(found, { command: [...usual, 'echo hello'], environment: [] });
});
