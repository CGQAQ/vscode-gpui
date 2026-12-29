import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const task = (label, extra = {}) => ({
  type: 'process', label, command: process.execPath, args: ['-e', 'console.log(process.cwd())'], ...extra,
});
const launchConfig = { name: 'Launch', type: 'inline', request: 'launch', program: 'test.js' };

async function fixture(t, config, tasks, { first = [], shared = false, own, inputs } = {}) {
  const p = project(t);
  const second = join(p.dir, 'engine');
  const file = join(p.dir, 'Team.code-workspace');
  const folders = [{ name: 'App', path: p.root }, { name: 'Engine', path: second }];
  const launchFile = { configurations: [{ ...launchConfig, ...config }] };
  for (const [i, { path }] of folders.entries()) {
    mkdirSync(join(path, '.vscode'), { recursive: true });
    writeFileSync(join(path, '.vscode/tasks.json'), JSON.stringify({ tasks: i && !shared ? tasks : first, inputs }));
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

test('debug launch asks after a nonzero exit, and dismissing the question aborts', async t => {
  const { h, start, finish } = await fixture(t, { preLaunchTask: 'Build' }, [task('Build', { args: ['-e', 'process.exit(7)'] })]);
  await start();
  h.result(await h.next('taskConfirm'), true);
  await finish();
  const question = await h.next('modalMessage');
  assert.match(question.text, /exit code 7/);
  h.result(question, undefined, false);
  assert.deepEqual(await h.message(), { started: false, active: false });
  await h.stop();
});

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

test('without its task a program can start anyway, and always from then on', async t => {
  const { h, start, waitState } = await fixture(t, { preLaunchTask: 'Build' }, [], { first: [task('Build')] });
  for (const [answer, started] of [[undefined, false], [3, true], [undefined, true]]) {
    await start();
    if (!started || answer) {
      const question = await h.next('modalMessage');
      assert.equal(question.text, "Could not find the task 'Build'.");
      h.result(question, answer, answer !== undefined);
    }
    assert.deepEqual(await h.message(), { started, active: started });
    if (!started) continue;
    h.send({ type: 'debug', action: 'stop' });
    await waitState('idle');
  }
  await h.stop();
});

test('the first of two tasks with the same name runs before a program', async t => {
  const { h, start } = await fixture(t, { preLaunchTask: 'Build' }, [task('Build', { args: ['--version'] }), task('Build')]);
  await start();
  const review = await h.next('taskConfirm');
  assert.deepEqual(review.command.slice(1), ['--version']);
  h.result(review, true);
  assert.deepEqual(await h.message(), { started: true, active: true });
  h.send({ type: 'debug', action: 'stop' });
  await h.stop();
});

test('a task in the background without a problem matcher leaves the start to the user, and runs on', async t => {
  const { h, start, waitState } = await fixture(t, { preLaunchTask: 'Build' },
    [task('Build', { isBackground: true, args: ['-e', "console.log('pid', process.pid); setInterval(() => {}, 1000)"] })]);
  await start();
  h.result(await h.next('taskConfirm'), true);
  let pid;
  while (!pid) pid = Number(/pid (\d+)/.exec((await h.next('task')).event.text)?.[1]);
  const question = await h.next('modalMessage');
  assert.equal(question.text, "The task 'Build' has not exited and doesn't have a 'problemMatcher' defined. Make sure to define a problem matcher for watch tasks.");
  h.result(question, 0);
  assert.deepEqual(await h.message(), { started: true, active: true });
  h.send({ type: 'debug', action: 'stop' });
  await waitState('idle');
  process.kill(pid, 0);
  // It runs already, so the next start doesn't wait.
  await start();
  assert.deepEqual(await h.message(), { started: true, active: true });
  h.send({ type: 'debug', action: 'stop' });
  await h.stop();
  assert.throws(() => process.kill(pid, 0), { code: 'ESRCH' });
});

test('without a default build task the user chooses one', async t => {
  const { h, start } = await fixture(t, { preLaunchTask: '${defaultBuildTask}' },
    [task('One', { group: 'build' }), task('Two', { group: 'build' }), task('Other')]);
  await start();
  const list = await h.take('Two');
  assert.equal(list.placeholder, 'Select the build task (there is no default build task defined)');
  assert.ok(!list.items.some(item => item.label === 'Other'));
  const review = await h.next('taskConfirm');
  assert.equal(review.name, 'Two');
  h.result(review, true);
  assert.deepEqual(await h.message(), { started: true, active: true });
  h.send({ type: 'debug', action: 'stop' });
  await h.stop();
});

test('adapter termination also requires a fresh cleanup approval', async t => {
  const { h, waitState } = await fixture(t,
    { terminateImmediately: true, postDebugTask: 'Cleanup' }, [task('Cleanup')]);
  h.send({ type: 'debug', action: 'start' });
  await waitState('idle');
  const review = await h.next('taskConfirm');
  assert.match(review.source, /^postDebugTask · Engine/);
  h.result(review, false, false);
  await h.stop();
});

test('a background preLaunchTask gates debugging, goes on after it and serves the next start', async t => {
  const { h, start, waitState, finish } = await fixture(t, {
    preLaunchTask: 'Watch', postDebugTask: 'Cleanup',
  }, [task('Watch', {
    isBackground: true,
    problemMatcher: { pattern: '$gcc', background: { activeOnStart: true, beginsPattern: '^begin$', endsPattern: { regexp: '^ready$' } } },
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
  const cleanUp = async () => {
    const review = await h.next('taskConfirm');
    assert.equal(review.name, 'Cleanup');
    h.result(review, true);
    assert.equal((await finish()).code, 0);
    process.kill(pid, 0);
  };
  await cleanUp();
  await start();
  assert.deepEqual(await h.message(), { started: true, active: true });
  h.send({ type: 'debug', action: 'stop' });
  await waitState('idle');
  await cleanUp();
  await h.stop();
  assert.throws(() => process.kill(pid, 0), { code: 'ESRCH' });
});

test('a task after the program that gets its value from the end of all tasks still runs', async t => {
  const { h, start, waitState, finish } = await fixture(t, { preLaunchTask: 'Watch', postDebugTask: 'End' }, [task('Watch', {
    isBackground: true, problemMatcher: { pattern: '$gcc', background: { activeOnStart: true, beginsPattern: '^begin$', endsPattern: '^ready$' } },
    args: ['-e', "console.log('ready'); setInterval(() => {}, 1000)"],
  }), task('End', { args: ['-e', "console.log('after')", '${input:end}'] })], {
    inputs: [{ id: 'end', type: 'command', command: 'workbench.action.tasks.terminate', args: 'terminateAll' }],
  });
  await start();
  h.result(await h.next('taskConfirm'), true);
  assert.deepEqual(await h.message(), { started: true, active: true });
  h.send({ type: 'debug', action: 'stop' });
  await waitState('idle');
  const command = await h.next('taskConfirm');
  assert.deepEqual(command.command, ['workbench.action.tasks.terminate', '"terminateAll"']);
  h.result(command, true);
  assert.equal((await finish()).cancelled, true);
  const last = await h.next('taskConfirm');
  assert.equal(last.name, 'End');
  assert.equal(last.command.at(-1), '${input:end}');
  h.result(last, true);
  const end = await finish();
  assert.equal(end.code, 0);
  assert.match(end.output, /after/);
  await h.stop();
});

test('debug launch asks after first-cycle diagnostics, while the watcher is still alive', async t => {
  const { h, start } = await fixture(t, { preLaunchTask: 'Watch' }, [task('Watch', {
    isBackground: true, problemMatcher: '$tsc-watch',
    args: ['-e', `console.log('a.ts(1,2): error TS100: expected value');
      console.log('[10:30:12] Found 1 error. Watching for file changes.');
      setTimeout(() => process.exit(4),8000)`],
  })]);
  await start();
  h.result(await h.next('taskConfirm'), true);
  const question = await h.next('modalMessage');
  assert.equal(question.text, "Error exists after running preLaunchTask 'Watch'.");
  h.result(question, 2);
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

test('debug launch waits for a search matcher on the final unterminated line, but trusts the exit code', async t => {
  const build = task('Build', {
    problemMatcher: { base: '$gcc', fileLocation: 'search' },
    args: ['-e', "process.stderr.write('index.c:1:1: error: build failed')"],
  });
  const { h, second, start, finish, waitState } = await fixture(t, { preLaunchTask: 'Build' }, [build]);
  mkdirSync(join(second, 'src'));
  const path = join(second, 'src', 'index.c');
  writeFileSync(path, '');
  await start();
  h.result(await h.next('taskConfirm'), true);
  assert.equal((await finish()).code, 0);
  assert.equal((await h.next('diagnostics')).items[0].path, path);
  await waitState('running');
  await h.stop();
});
