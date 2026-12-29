import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const command = (label, source = '', options = {}) => ({
  label, type: 'process', command: process.execPath, hide: true, ...options,
  args: ['-e', "const fs = require('node:fs'); fs.appendFileSync('log', " + JSON.stringify(label + '\n') + '); ' + source],
});
async function setup(t, tasks, ...extensions) {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({ version: '2.0.0', tasks }));
  const h = await launch(t, p, ...extensions);
  async function choose() {
    h.send({ type: 'task', op: 'pick', group: 'build' });
    const pick = await h.take('build');
    assert.deepEqual(pick.items.map(item => item.label), ['build']);
  }
  const log = join(p.root, 'log');
  const lines = () => existsSync(log) ? readFileSync(log, 'utf8').trim().split('\n') : [];
  async function approve(names) {
    const before = lines();
    for (const [i, name] of names.entries()) {
      const review = await h.next('taskConfirm');
      assert.equal(review.name, name);
      assert.equal(review.more, i + 1 < names.length);
      if (names.length > 1) {
        assert.equal(review.step, i + 1);
        assert.equal(review.total, names.length);
      }
      assert.deepEqual(lines(), before);
      h.result(review, true);
    }
  }
  async function result() {
    let output = '';
    for (;;) {
      const { event } = await h.next('task');
      if (event.op === 'ended') return { ...event, output };
      if (event.op === 'output') output += event.text;
    }
  }
  return { h: { ...h, root: p.root }, lines, choose, approve, result };
}

const build = dependsOn => ({ label: 'build', group: 'build', dependsOn });

test('sequence resolves hidden and nested tasks, reviews first, and runs shared prerequisites once', async t => {
  const { h, lines, choose, approve, result } = await setup(t, [
    command('common'), command('a', '', { dependsOn: 'common' }),
    command('b', '', { dependsOn: 'common' }),
    { label: 'nested', dependsOn: ['a', 'b', 'a'], dependsOrder: 'sequence' },
    command('build', '', { ...build('nested'), hide: false }),
  ]);
  await choose();
  await approve(['common', 'a', 'b', 'build']);
  const end = await result();
  assert.equal(end.code, 0);
  assert.equal(end.cancelled, false);
  assert.deepEqual(lines(), ['common', 'a', 'b', 'build']);
  await h.stop();
});

test('parallel dependencies rendezvous before the grouped task completes', async t => {
  const wait = name => "const timer = setInterval(() => { if (fs.readFileSync('log','utf8').includes('" +
    name + "')) process.exit(0) }, 10); setTimeout(() => process.exit(1), 3000)";
  const { h, lines, choose, approve, result } = await setup(t, [
    command('first', wait('second')), command('second', wait('first')),
    { ...build(['first', 'second']), dependsOrder: 'parallel' },
  ]);
  await choose();
  await approve(['first', 'second']);
  assert.equal((await result()).code, 0);
  assert.deepEqual(lines().sort(), ['first', 'second']);
  await h.stop();
});

test('cancelling a later review launches nothing and permits another selection', async t => {
  const { h, lines, choose } = await setup(t, [command('one'), command('two'), build(['one', 'two'])]);
  await choose();
  h.result(await h.next('taskConfirm'), true);
  h.result(await h.next('taskConfirm'), false, false);
  await choose();
  h.result(await h.next('taskConfirm'), false, false);
  await h.stop();
  assert.deepEqual(lines(), []);
});

test('a failed dependency prevents the parent command, and its parallel siblings come to their end', async t => {
  const { h, lines, choose, approve, result } = await setup(t, [
    command('fail', 'process.exit(9)'), command('wait', "setTimeout(() => fs.appendFileSync('log', 'waited\\n'), 600)"),
    command('build', '', { ...build(['fail', 'wait']), hide: false }),
  ]);
  await choose();
  await approve(['fail', 'wait', 'build']);
  const end = await result();
  assert.equal(end.code, 9);
  assert.match(end.error, /fail.*9/);
  assert.match(end.output, /✗ fail failed\. Exit code 9/);
  assert.equal(end.cancelled, false);
  assert.deepEqual(lines().sort(), ['fail', 'wait', 'waited']);
  await h.stop();
});

test('a sequence ends with the first failure', async t => {
  const { h, lines, choose, approve, result } = await setup(t, [
    command('one'), command('two', 'process.exit(3)'), command('three'),
    { ...build(['one', 'two', 'three']), dependsOrder: 'sequence' },
  ]);
  await choose();
  await approve(['one', 'two', 'three']);
  assert.equal((await result()).code, 3);
  assert.deepEqual(lines(), ['one', 'two']);
  await h.stop();
});

test('Stop terminates every active dependency and prevents pending commands', async t => {
  const source = 'console.log("ready", process.pid); setInterval(() => {}, 1000)';
  const { h, lines, choose, approve, result } = await setup(t, [
    command('a', source), command('b', source), command('build', '', { ...build(['a', 'b']), hide: false }),
  ]);
  await choose();
  await approve(['a', 'b', 'build']);
  const pids = [];
  while (pids.length < 2) {
    const { event } = await h.next('task');
    const match = /ready (\d+)/.exec(event.text);
    if (match) pids.push(Number(match[1]));
  }
  h.send({ type: 'task', op: 'stop' });
  assert.equal((await result()).cancelled, true);
  assert.deepEqual(lines().sort(), ['a', 'b']);
  for (const pid of pids) assert.throws(() => process.kill(pid, 0), { code: 'ESRCH' });
  await h.stop();
});

test('provider definitions resolve as dependencies before a compound label runs', async t => {
  const definition = { type: 'gpui-greeting', text: 'hello' };
  const { h, choose, approve, result } = await setup(t, [
    { label: 'greet', ...definition, hide: true }, build(definition),
  ], resolve('../examples/tasks-extension'));
  await choose();
  await approve(['greet']);
  const end = await result();
  assert.equal(end.code, 0);
  assert.match(end.output, /hello/);
  await h.stop();
});

for (const [name, dependency, text, ran] of [
  ['circular', { label: 'bad', dependsOn: 'build' }, /^There is a dependency cycle\. See task "build"\.$/, []],
  ['unknown', { label: 'bad', dependsOn: 'absent' }, /^Couldn't resolve dependent task 'absent' in workspace folder 'file:.*'$/, ['build']],
]) {
  test('a group with a dependency that is ' + name + ' says so and runs the rest', async t => {
    const { h, lines, choose, approve, result } = await setup(t, [
      command('first'), dependency, command('build', '', { ...build(['first', 'bad']), hide: false }),
    ]);
    await choose();
    assert.match((await h.next('message')).text, text);
    await approve(['first', 'build']);
    const end = await result();
    assert.equal(end.code, ran.length ? 0 : undefined);
    if (!ran.length) assert.match(end.error, text);
    assert.deepEqual(lines(), ['first', ...ran]);
    await h.stop();
  });
}

test('servers without a problem matcher run side by side until somebody stops them', async t => {
  const server = name => command(name, 'console.log("up", process.pid); setInterval(() => {}, 1000)', { isBackground: true });
  const { h, choose, approve, result } = await setup(t, [server('api'), server('web'), build(['api', 'web'])]);
  await choose();
  await approve(['api', 'web']);
  const pids = [];
  while (pids.length < 2) {
    const { event } = await h.next('task');
    assert.notEqual(event.op, 'ended');
    for (const [, pid] of event.text?.matchAll(/up (\d+)/g) ?? []) pids.push(Number(pid));
  }
  h.send({ type: 'task', op: 'stop' });
  assert.equal((await result()).cancelled, true);
  for (const pid of pids) assert.throws(() => process.kill(pid, 0), { code: 'ESRCH' });
  await h.stop();
});

test('a group waits for a task that somebody else has started, and does not start it again', async t => {
  const { h, lines, choose, approve } = await setup(t, [
    command('slow', "console.log('up'); const at = setInterval(() => { if (fs.existsSync('go')) { clearInterval(at); fs.appendFileSync('log', 'done\\n'); } }, 20)", { hide: false }),
    command('build', "fs.appendFileSync('log', 'end\\n')", { ...build('slow'), hide: false }),
  ]);
  h.send({ type: 'task', op: 'pick' });
  await h.take('slow');
  await approve(['slow']);
  while (!(await h.next('task')).event.text?.includes('up')) {}
  await choose();
  const review = await h.next('taskConfirm');
  assert.equal(review.name, 'build');
  assert.equal(review.total, undefined);
  h.result(review, true);
  while (!((await h.next('task')).event.op === 'started')) {}
  assert.deepEqual(lines(), ['slow']);
  writeFileSync(join(h.root, 'go'), '');
  for (let ends = 0; ends < 2;) {
    const { event } = await h.next('task');
    if (event.op !== 'ended') continue;
    assert.equal(event.code, 0);
    ends++;
  }
  assert.deepEqual(lines(), ['slow', 'done', 'build', 'end']);
  await h.stop();
});

test('extension fetchTasks followed by executeTask preserves hidden cross-type dependencies', async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({ tasks: [command('compile'), { ...build('compile'), type: 'shell' }] }));
  const fixture = join(p.dir, 'api');
  mkdirSync(fixture);
  writeFileSync(join(fixture, 'package.json'), JSON.stringify({
    name: 'api', publisher: 'gpui', version: '1.0.0', engines: { vscode: '^1.80.0' },
    main: './extension.cjs', contributes: { commands: [{ command: 'api.build', title: 'Build' }] },
  }));
  writeFileSync(join(fixture, 'extension.cjs'), `
    const v = require('vscode');
    exports.activate = () => v.commands.registerCommand('api.build', async () => {
      const tasks = await v.tasks.fetchTasks({ type: 'shell' });
      const build = tasks.find(t => t.name === 'build');
      const events = [];
      v.tasks.onDidStartTask(e => events.push('start ' + e.execution.task.name));
      v.tasks.onDidEndTask(e => {
        events.push('end ' + e.execution.task.name);
        if (e.execution.task.name === 'build') v.window.showInformationMessage(JSON.stringify(events));
      });
      await v.tasks.executeTask(build);
    });`);
  const h = await launch(t, p, fixture);
  h.command('api.build');
  const review = await h.next('taskConfirm');
  assert.equal(review.name, 'compile');
  h.result(review, true);
  assert.deepEqual(await h.message(), ['start build', 'start compile', 'end compile', 'end build']);
  await h.stop();
});

test('stopping during the review chain withdraws approvals and forgets late responses', async t => {
  const { h, lines, choose, result } = await setup(t, [command('one'), command('two'), build(['one', 'two'])]);
  await choose();
  h.result(await h.next('taskConfirm'), true);
  const next = await h.next('taskConfirm');
  h.send({ type: 'task', op: 'stop' });
  assert.equal((await result()).cancelled, true);
  h.result(next, true);
  await choose();
  h.result(await h.next('taskConfirm'), false, false);
  await h.stop();
  assert.deepEqual(lines(), []);
});

const watch = (script, problemMatcher = { base: '$gcc', background: {
  beginsPattern: { regexp: '^building$' }, endsPattern: '^ready$',
} }) => command('watch', script, { isBackground: true, problemMatcher });

test('a dependency waits for a full watcher cycle, which goes on as a run of its own for the next one', async t => {
  const watcher = watch(`
    fs.writeFileSync('pid', String(process.pid));
    console.log('ready'); // An end marker without a start must not unlock the build.
    setTimeout(() => {
      console.log('building');
      process.stdout.write('\\x1b[32mrea');
      setTimeout(() => { fs.writeFileSync('compiled',''); console.log('dy\\x1b[0m') }, 150);
    }, 180);
    setTimeout(() => process.exit(9), 8000);`);
  const consumer = command('build', `
    if (!fs.existsSync('compiled')) process.exit(1);
    process.kill(Number(fs.readFileSync('pid')), 0);`, { ...build('watch'), hide: false });
  const { h, lines, choose, approve, result } = await setup(t, [watcher, consumer]);
  await choose();
  await approve(['watch', 'build']);
  async function ended() {
    let watch;
    for (;;) {
      const { event } = await h.next('task');
      if (event.op === 'split') watch = event;
      if (event.op === 'ended') return { ...event, watch };
    }
  }
  const end = await ended();
  assert.equal(end.code, 0, JSON.stringify(end));
  assert.equal(end.cancelled, false);
  assert.equal(end.watch.name, 'watch');
  assert.notEqual(end.watch.run, end.run);
  assert.deepEqual(lines(), ['watch', 'build']);
  const pid = Number(readFileSync(join(h.root, 'pid'), 'utf8'));
  process.kill(pid, 0);
  await choose();
  const review = await h.next('taskConfirm');
  assert.equal(review.name, 'build');
  assert.equal(review.total, undefined);
  h.result(review, true);
  const second = await ended();
  assert.equal(second.code, 0);
  assert.equal(second.watch, undefined);
  assert.deepEqual(lines(), ['watch', 'build', 'build']);
  h.send({ type: 'task', op: 'stop', run: end.watch.run });
  const last = await ended();
  assert.equal(last.run, end.watch.run);
  assert.equal(last.cancelled, true);
  assert.throws(() => process.kill(pid, 0), { code: 'ESRCH' });
  await h.stop();
});

test('a watcher that ends well before its first round is no failure', async t => {
  const { h, choose, lines, approve, result } = await setup(t, [
    watch("console.log('building')"), command('build', '', { ...build('watch'), hide: false }),
  ]);
  await choose();
  await approve(['watch', 'build']);
  assert.equal((await result()).code, 0);
  assert.deepEqual(lines(), ['watch', 'build']);
  await h.stop();
});

test('termination before a watcher is ready prevents pending commands', async t => {
  const { h, lines, choose, approve, result } = await setup(t, [
    watch("console.log('building'); setTimeout(() => {}, 8000)"),
    command('build', '', { ...build('watch'), hide: false }),
  ]);
  await choose();
  await approve(['watch', 'build']);
  while (!(await h.next('task')).event.text?.includes('building')) {}
  h.send({ type: 'task', op: 'stop' });
  assert.equal((await result()).cancelled, true);
  assert.deepEqual(lines(), ['watch']);
  await h.stop();
});

test('a dependency on a malformed watcher waits for its end', async t => {
  const { h, choose, approve, result, lines } = await setup(t, [
    watch('', { pattern: '$gcc', background: { beginsPattern: 'start', endsPattern: '[' } }), build('watch'),
  ]);
  await choose();
  assert.match((await h.next('message')).text, /The string \[ is not a valid regular expression/);
  await approve(['watch']);
  assert.equal((await result()).code, 0);
  assert.deepEqual(lines(), ['watch']);
  await h.stop();
});

test('a failed watcher exit cannot unlock a dependency while final output is flushed', async t => {
  const { h, choose, approve, result, lines } = await setup(t, [
    watch("process.stdout.write('building\\nready'); process.exitCode = 7"),
    command('build', '', { ...build('watch'), hide: false }),
  ]);
  await choose();
  await approve(['watch', 'build']);
  assert.equal((await result()).code, 7);
  assert.deepEqual(lines(), ['watch']);
  await h.stop();
});

test('a large batch of watcher output cannot drop readiness transitions', async t => {
  const { h, choose, approve, result, lines } = await setup(t, [
    watch("console.log('building'); console.log('log\\n'.repeat(900)); console.log('ready'); setTimeout(()=>{},8000)"),
    command('build', '', { ...build('watch'), hide: false }),
  ]);
  await choose();
  await approve(['watch', 'build']);
  const end = await result();
  assert.equal(end.code, 0, end.error);
  assert.deepEqual(lines(), ['watch', 'build']);
  await h.stop();
});
