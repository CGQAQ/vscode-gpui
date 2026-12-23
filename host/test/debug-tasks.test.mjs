import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const task = (label, extra = {}) => ({
  type: 'process', label, command: process.execPath, args: ['-e', 'console.log(process.cwd())'], ...extra,
});
const launchConfig = { name: 'Launch', type: 'inline', request: 'launch', program: 'test.js' };

async function fixture(t, config, tasks, { first = [], shared = false, own } = {}) {
  const p = project(t);
  const second = join(p.dir, 'engine');
  const file = join(p.dir, 'Team.code-workspace');
  const folders = [{ name: 'App', path: p.root }, { name: 'Engine', path: second }];
  const launchFile = { configurations: [{ ...launchConfig, ...config }] };
  for (const [i, { path }] of folders.entries()) {
    mkdirSync(join(path, '.vscode'), { recursive: true });
    writeFileSync(join(path, '.vscode/tasks.json'), JSON.stringify({ tasks: i && !shared ? tasks : first }));
    if (i && !shared) writeFileSync(join(path, '.vscode/launch.json'), JSON.stringify(launchFile));
  }
  writeFileSync(file, JSON.stringify({ folders, ...(shared ? { launch: launchFile, tasks: { tasks } } : {}) }));
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(folders), CODE_GPUI_WORKSPACE_FILE: file };
  if (own) {
    mkdirSync(join(p.dir, 'state'));
    writeFileSync(join(p.dir, 'state/tasks.json'), JSON.stringify({ tasks: own }));
  }
  const h = await launch(t, p, resolve('test/inline-debug'));
  async function start() {
    if (shared) h.send({ type: 'debug', action: 'start', file: p.path });
    else h.command('inline.startTaskLaunch');
    h.result(await h.next('pick'), 0);
  }
  async function waitState(status) {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === 'state' && update.status === status) return;
    }
  }
  async function finish() {
    let output = '';
    for (;;) {
      const { event } = await h.next('task');
      if (event.op === 'ended') return { ...event, output };
      if (event.op === 'output') output += event.text;
    }
  }
  return { h, p, second, start, waitState, finish };
}

test('debug hooks review a hidden dependency, default build and post task in the launch folder', async t => {
  const build = task('Build', { group: { kind: 'build', isDefault: true }, dependsOn: 'Prepare' });
  const { h, second, start, finish, waitState } = await fixture(t, {
    preLaunchTask: '${defaultBuildTask}', postDebugTask: { type: 'process', task: 'Cleanup' },
  }, [task('Prepare', { hide: true }), build, task('Cleanup', { hide: true })], {
    first: [task('Prepare'), build, task('Cleanup')],
  });
  await start();
  for (const name of ['Prepare', 'Build']) {
    const review = await h.next('taskConfirm');
    assert.equal(review.name, name);
    assert.match(review.source, /^preLaunchTask · Engine/);
    assert.equal(review.cwd, second);
    assert.equal(review.more, name === 'Prepare');
    h.result(review, true);
  }
  const end = await finish();
  assert.equal(end.code, 0);
  assert.ok(end.output.includes(second));
  assert.deepEqual(await h.message(), { started: true, active: true });
  h.send({ type: 'debug', action: 'stop' });
  await waitState('idle');
  const review = await h.next('taskConfirm');
  assert.match(review.source, /^postDebugTask · Engine/);
  assert.equal(review.name, 'Cleanup');
  assert.equal(review.cwd, second);
  h.result(review, true);
  assert.equal((await finish()).output.trim(), second);
  await h.stop();
});

test('debug hooks take tasks of the user when the launch folder has none with the name', async t => {
  const { h, start, waitState, finish } = await fixture(t, { preLaunchTask: 'Build', postDebugTask: 'Mine' },
    [task('Build')], { own: [task('Build'), task('Mine')] });
  await start();
  const review = await h.next('taskConfirm');
  assert.match(review.source, /^preLaunchTask · Engine/);
  h.result(review, true);
  await finish();
  assert.deepEqual(await h.message(), { started: true, active: true });
  h.send({ type: 'debug', action: 'stop' });
  await waitState('idle');
  const mine = await h.next('taskConfirm');
  assert.equal(mine.name, 'Mine');
  assert.match(mine.source, /^postDebugTask · .*User/);
  h.result(mine, true);
  assert.equal((await finish()).code, 0);
  await h.stop();
});

test('declining preLaunchTask prevents adapter creation and a retry requires fresh approval', async t => {
  const { h, start } = await fixture(t, { preLaunchTask: 'Build', postDebugTask: 'Cleanup' },
    [task('Build'), task('Cleanup')]);
  for (let i = 0; i < 2; ++i) {
    await start();
    const review = await h.next('taskConfirm');
    assert.equal(review.name, 'Build');
    h.result(review, false, false);
    assert.deepEqual(await h.message(), { started: false, active: false });
  }
  await h.stop();
});

for (const [name, build, pattern] of [
  ['nonzero exit', task('Build', { args: ['-e', 'process.exit(7)'] }), /Exit code 7/],
  ['matched errors', task('Build', { problemMatcher: '$gcc', args: ['-e', "console.log('test.js:1:1: error: failed')"] }), /problem matcher/],
]) {
  test('debug launch aborted after ' + name, async t => {
    const { h, start, finish } = await fixture(t, { preLaunchTask: 'Build' }, [build]);
    await start();
    h.result(await h.next('taskConfirm'), true);
    await finish();
    const notice = await h.next('message');
    assert.equal(notice.level, 'warn');
    assert.match(notice.text, pattern);
    assert.deepEqual(await h.message(), { started: false, active: false });
    await h.stop();
  });
}

test('Stop Debugging cancels pending task consent and a late reply cannot start the adapter', async t => {
  const { h, start, finish } = await fixture(t, { preLaunchTask: 'Build' }, [task('Build')]);
  await start();
  const review = await h.next('taskConfirm');
  h.send({ type: 'debug', action: 'stop' });
  assert.equal((await finish()).cancelled, true);
  h.result(review, true);
  assert.deepEqual(await h.message(), { started: false, active: false });
  await h.stop();
});

test('terminating a running preLaunchTask prevents launch', async t => {
  const { h, start, finish } = await fixture(t, { preLaunchTask: 'Build' },
    [task('Build', { args: ['-e', 'setTimeout(() => {}, 10000)'] })]);
  await start();
  h.result(await h.next('taskConfirm'), true);
  assert.equal((await h.next('task')).event.op, 'started');
  h.send({ type: 'task', op: 'stop' });
  assert.equal((await finish()).cancelled, true);
  assert.deepEqual(await h.message(), { started: false, active: false });
  await h.stop();
});

test('workspace-level launch resolves shared tasks only and preserves launch file variables', async t => {
  const { h, p, start, waitState } = await fixture(t,
    { preLaunchTask: 'Build', postDebugTask: 'Cleanup' },
    [task('Build', { args: ['-e', 'process.exit(0)', '${file}'] }), task('Cleanup')],
    { shared: true, first: [task('Build'), task('Cleanup')] });
  await start();
  const build = await h.next('taskConfirm');
  assert.match(build.source, /Team\.code-workspace/);
  assert.equal(build.command.at(-1), p.path);
  h.result(build, true);
  await waitState('running');
  h.send({ type: 'debug', action: 'stop' });
  await waitState('idle');
  const post = await h.next('taskConfirm');
  assert.match(post.source, /^postDebugTask · Team\.code-workspace/);
  h.result(post, false, false);
  await h.stop();
});

for (const [name, tasks, pattern] of [
  ['missing in selected folder', [], /Unknown preLaunchTask/],
  ['ambiguous', [task('Build'), task('Build', { args: ['-v'] })], /Ambiguous preLaunchTask/],
  ['background', [task('Build', { isBackground: true })], /requires a foreground task/],
]) {
  test('rejects ' + name + ' debug task before review', async t => {
    const { h } = await fixture(t, { preLaunchTask: 'Build' }, tasks, { first: [task('Build')] });
    h.send({ type: 'debug', action: 'start' });
    h.result(await h.next('pick'), 0);
    const error = await h.next('error');
    assert.match(error.text, pattern);
    await h.stop('Error: ' + error.text);
  });
}

test('adapter termination also requires a fresh cleanup approval', async t => {
  const { h, waitState } = await fixture(t,
    { terminateImmediately: true, postDebugTask: 'Cleanup' }, [task('Cleanup')]);
  h.send({ type: 'debug', action: 'start' });
  h.result(await h.next('pick'), 0);
  await waitState('idle');
  const review = await h.next('taskConfirm');
  assert.match(review.source, /^postDebugTask · Engine/);
  h.result(review, false, false);
  await h.stop();
});

test('a background preLaunchTask gates debugging and is reaped before postDebugTask review', async t => {
  const { h, start, waitState, finish } = await fixture(t, {
    preLaunchTask: 'Watch', postDebugTask: 'Cleanup',
  }, [task('Watch', {
    isBackground: true,
    problemMatcher: { background: { activeOnStart: true, beginsPattern: '^begin$', endsPattern: { regexp: '^ready$' } } },
    args: ['-e', "console.log('pid',process.pid); console.log('ready'); setTimeout(() => process.exit(4),8000)"],
  }), task('Cleanup')]);
  await start();
  h.result(await h.next('taskConfirm'), true);
  assert.deepEqual(await h.message(), { started: true, active: true });
  let pid;
  while (!pid) {
    const { event } = await h.next('task');
    assert.notEqual(event.op, 'ended');
    pid = Number(/pid (\d+)/.exec(event.text)?.[1]);
  }
  process.kill(pid, 0);
  h.send({ type: 'debug', action: 'stop' });
  await waitState('idle');
  const review = await h.next('taskConfirm');
  assert.equal(review.name, 'Cleanup');
  assert.throws(() => process.kill(pid, 0), { code: 'ESRCH' });
  assert.equal((await finish()).code, 0);
  h.result(review, true);
  assert.equal((await finish()).code, 0);
  await h.stop();
});

test('debug launch fails on first-cycle diagnostics even while a watcher is still alive', async t => {
  const { h, start, finish } = await fixture(t, { preLaunchTask: 'Watch' }, [task('Watch', {
    isBackground: true, problemMatcher: '$tsc-watch',
    args: ['-e', `console.log('a.ts(1,2): error TS100: expected value');
      console.log('[10:30:12] Found 1 error. Watching for file changes.');
      setTimeout(() => process.exit(4),8000)`],
  })]);
  await start();
  h.result(await h.next('taskConfirm'), true);
  assert.match((await finish()).error, /problem matcher/);
  assert.match((await h.next('message')).text, /preLaunchTask/);
  assert.deepEqual(await h.message(), { started: false, active: false });
  await h.stop();
});

test('Stop Debugging cancels a watcher still waiting for its first ready signal', async t => {
  const { h, start, finish } = await fixture(t, { preLaunchTask: 'Watch' }, [task('Watch', {
    isBackground: true, problemMatcher: '$tsc-watch',
    args: ['-e', "console.log('Waiting',process.pid); setTimeout(()=>{},8000)"],
  })]);
  await start();
  h.result(await h.next('taskConfirm'), true);
  let pid;
  while (!pid) pid = Number(/Waiting (\d+)/.exec((await h.next('task')).event.text)?.[1]);
  h.send({ type: 'debug', action: 'stop' });
  assert.equal((await finish()).cancelled, true);
  assert.throws(() => process.kill(pid, 0), { code: 'ESRCH' });
  assert.deepEqual(await h.message(), { started: false, active: false });
  await h.stop();
});

test('debug launch waits for a search matcher on the final unterminated line', async t => {
  const build = task('Build', {
    problemMatcher: { base: '$gcc', fileLocation: 'search' },
    args: ['-e', "process.stderr.write('index.c:1:1: error: build failed')"],
  });
  const { h, second, start, finish } = await fixture(t, { preLaunchTask: 'Build' }, [build]);
  mkdirSync(join(second, 'src'));
  const path = join(second, 'src', 'index.c');
  writeFileSync(path, '');
  await start();
  h.result(await h.next('taskConfirm'), true);
  assert.equal((await finish()).code, 0);
  assert.equal((await h.next('diagnostics')).items[0].path, path);
  assert.match((await h.next('message')).text, /problem matcher/);
  assert.deepEqual(await h.message(), { started: false, active: false });
  await h.stop();
});
