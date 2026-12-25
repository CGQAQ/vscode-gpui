import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const run = (h, name) => h.send({ type: 'command', id: 'workbench.action.tasks.runTask', args: [name] });
const control = (h, op, run) => h.send({ type: 'task', op, run });
const terminal = (h, id, op, fields) => h.send({ type: 'terminal', id, op, ...fields });
const output = (h, id, line) => terminal(h, id, 'shellOutput', { data: Buffer.from(line + '\n').toString('base64') });

async function next(h, op, run) {
  const { event } = await h.next('task');
  assert.equal(event.op, op);
  if (run) assert.equal(event.run, run);
  return event;
}

async function pane(h, op) {
  let event;
  do { event = (await h.next('terminal')).event; } while (event.op === 'status');
  assert.equal(event.op, op);
  return event.id;
}

// Simulate the native PTY so that independent runs finish in exactly the
// order requested, without sleeps or relying on subprocess scheduling.
async function setup(t, tasks) {
  const p = project(t);
  p.env = { CODE_GPUI_TASK_TERMINALS: '1' };
  mkdirSync(join(p.root, '.vscode'));
  const configure = tasks => writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({
    tasks: tasks.map(task => ({
      type: 'process', command: 'compile', presentation: { reveal: 'never', close: true }, ...task,
    })),
  }));
  configure(tasks);
  const h = await launch(t, p);
  async function review(name) {
    run(h, name);
    const request = await h.next('taskConfirm');
    assert.ok(request.run);
    assert.equal(request.name, name);
    return request;
  }
  async function start(request) {
    h.result(request, true);
    const started = await next(h, 'started', request.run);
    assert.equal(started.name, request.name);
    return { run: request.run, id: await pane(h, 'open') };
  }
  async function finish(job, cancelled, code = 0) {
    terminal(h, job.id, 'exit', { code });
    assert.equal(await pane(h, 'close'), job.id);
    const end = await next(h, 'ended', job.run);
    assert.equal(end.cancelled, cancelled);
    return end;
  }
  return { h, configure, review, start, finish };
}

test('independent approvals, output and exit codes stay with the right task despite stale controls', async t => {
  const { h, review, start, finish } = await setup(t, [{ label: 'Build' }, { label: 'Test' }]);
  const first = await review('Build');
  const second = await review('Test');
  assert.notEqual(first.run, second.run);
  const a = await start(second);
  const b = await start(first);
  output(h, a.id, 'Test output');
  assert.match((await next(h, 'output', a.run)).text, /Test output/);
  output(h, b.id, 'Build output');
  assert.match((await next(h, 'output', b.run)).text, /Build output/);
  assert.equal((await finish(a, false, 9)).code, 9);
  const c = await start(await review('Test'));
  control(h, 'stop', a.run);
  control(h, 'restart', a.run);
  control(h, 'stop', b.run);
  assert.equal(await pane(h, 'stopTask'), b.id);
  await finish(b, true);
  await finish(c, false);
  await h.stop();
});

test('Stop All cancels outstanding approvals and live tasks without accepting late replies', async t => {
  const { h, review, start, finish } = await setup(t, [{ label: 'Watch' }, { label: 'Compile' }]);
  const watch = await start(await review('Watch'));
  const pending = await review('Compile');
  control(h, 'stopAll');
  assert.equal((await next(h, 'dismissReview')).id, pending.requestId);
  assert.equal((await next(h, 'ended', pending.run)).cancelled, true);
  assert.equal(await pane(h, 'stopTask'), watch.id);
  await finish(watch, true);
  h.result(pending, true);
  const retry = await review('Compile');
  assert.notEqual(pending.run, retry.run);
  await finish(await start(retry), false);
  await h.stop();
});

test('same-task concurrent runs count pending reviews and keep independent live problem matchers', async t => {
  const { h, review, start, finish } = await setup(t, [{
    label: 'Watch', problemMatcher: '$gcc', runOptions: { instanceLimit: 2 },
  }]);
  const a = await start(await review('Watch'));
  output(h, a.id, 'a.c:1:1: warning: oldest');
  await next(h, 'output', a.run);
  const diagnostics = async () => (await h.next('diagnostics')).items.map(i => i.message).sort();
  assert.deepEqual(await diagnostics(), ['oldest']);
  const pending = await review('Watch');
  run(h, 'Watch');
  await next(h, 'reveal', pending.run);
  const full = await h.next('pick');
  assert.equal(full.placeholder, 'Select an instance to terminate');
  assert.deepEqual(full.items.map(item => item.description), ['#1', '#2']);
  h.result(full, undefined, false);
  const b = await start(pending);
  output(h, b.id, 'b.c:1:1: warning: second');
  await next(h, 'output', b.run);
  assert.deepEqual(await diagnostics(), ['oldest', 'second']);
  await finish(a, false);
  // What a run finds takes the place of older problems once it is done.
  const c = await start(await review('Watch'));
  output(h, c.id, 'c.c:1:1: warning: latest');
  await next(h, 'output', c.run);
  assert.deepEqual(await diagnostics(), ['latest', 'oldest', 'second']);
  await finish(c, false);
  assert.deepEqual(await diagnostics(), ['latest']);
  await finish(b, false);
  await h.stop();
});

test('a task whose runs are all in use ends one of them, says so, or does nothing', async t => {
  const task = (label, instancePolicy, instanceLimit) => ({ label, runOptions: { instancePolicy, instanceLimit } });
  const { h, review, start, finish } = await setup(t, [
    task('Newest', 'terminateNewest', 2), task('Oldest', 'terminateOldest', 2), task('Warn', 'warn'), task('Silent', 'silent'), task('Ask'),
  ]);
  for (const [name, index] of [['Newest', 1], ['Oldest', 0]]) {
    const jobs = [await start(await review(name)), await start(await review(name))];
    run(h, name);
    await next(h, 'reveal', jobs[1].run);
    assert.equal(await pane(h, 'stopTask'), jobs[index].id);
    await finish(jobs[index], true);
    const again = await start(await h.next('taskConfirm'));
    await finish(again, false);
    await finish(jobs[1 - index], false);
  }
  const warn = await start(await review('Warn'));
  run(h, 'Warn');
  await next(h, 'reveal', warn.run);
  assert.equal((await h.next('message')).text, 'The instance limit for this task has been reached.');
  await finish(warn, false);
  const silent = await start(await review('Silent'));
  run(h, 'Silent');
  await next(h, 'reveal', silent.run);
  await finish(silent, false);
  // A review makes room, too.
  const asked = await review('Ask');
  run(h, 'Ask');
  await next(h, 'reveal', asked.run);
  h.result(await h.next('pick'), 0);
  assert.equal((await next(h, 'dismissReview')).id, asked.requestId);
  await next(h, 'ended', asked.run);
  await finish(await start(await h.next('taskConfirm')), false);
  await h.stop();
});

test('targeted restart re-fetches its own task and restarting all standalone tasks asks for fresh approvals', async t => {
  const { h, configure, review, start, finish } = await setup(t, [{ label: 'A' }, { label: 'B' }]);
  const a = await start(await review('A'));
  const b = await start(await review('B'));
  configure([{ label: 'A', args: ['changed'] }, { label: 'B' }]);
  control(h, 'restart', a.run);
  assert.equal(await pane(h, 'stopTask'), a.id);
  await finish(a, true);
  const reviewA = await h.next('taskConfirm');
  assert.equal(reviewA.name, 'A');
  assert.equal(reviewA.command.at(-1), 'changed');
  const replacement = await start(reviewA);
  control(h, 'restartAll');
  const stopping = [await pane(h, 'stopTask'), await pane(h, 'stopTask')];
  assert.deepEqual(new Set(stopping), new Set([replacement.id, b.id]));
  await finish(b, true);
  await finish(replacement, true);
  const pending = [await h.next('taskConfirm'), await h.next('taskConfirm')];
  assert.deepEqual(pending.map(i => i.name).sort(), ['A', 'B']);
  assert.equal(new Set([a.run, b.run, replacement.run, ...pending.map(i => i.run)]).size, 5);
  for (const item of pending) h.result(item, false, false);
  await h.stop();
});

test('a stale terminate picker cannot stop a replacement task', async t => {
  const { h, review, start, finish } = await setup(t, [{ label: 'A' }, { label: 'B' }]);
  const a = await start(await review('A'));
  const b = await start(await review('B'));
  h.command('workbench.action.tasks.terminate');
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(x => x.label), ['A', 'B']);
  await finish(a, false);
  const replacement = await start(await review('A'));
  h.result(pick, 0);
  h.send({ type: 'command', id: 'workbench.action.tasks.terminate', args: ['B'] });
  assert.equal(await pane(h, 'stopTask'), b.id);
  await finish(b, true);
  await finish(replacement, false);
  await h.stop();
});

test('identical concurrent CustomExecution DTOs retain the right callback and exact terminate handle', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'instances', publisher: 'test', version: '1.0.0', engines: { vscode: '^1.100.0' }, main: './index.cjs',
    contributes: { commands: ['start', 'stop', 'list'].map(command => ({ command: 'instance.' + command, title: command })) },
  }));
  function activate() {
    const v = require('vscode');
    const executions = new Map();
    v.commands.registerCommand('instance.start', async name => {
      const callback = new v.CustomExecution(async () => {
        const output = new v.EventEmitter();
        const closed = new v.EventEmitter();
        return {
          onDidWrite: output.event, onDidClose: closed.event,
          open: () => output.fire(name + '\n'), close: () => closed.fire(0),
        };
      });
      const task = new v.Task({ type: 'custom' }, v.TaskScope.Workspace, 'Watch', 'Test', callback);
      task.runOptions = { instanceLimit: 2 };
      executions.set(name, await v.tasks.executeTask(task));
    });
    v.commands.registerCommand('instance.stop', name => executions.get(name).terminate());
    v.commands.registerCommand('instance.list', () => {
      const live = v.tasks.taskExecutions;
      const names = [...executions].filter(([, e]) => live.includes(e)).map(([name]) => name);
      v.window.showInformationMessage(JSON.stringify(names));
    });
  }
  writeFileSync(join(p.dir, 'index.cjs'), 'exports.activate = ' + activate.toString());
  const h = await launch(t, p, p.dir);
  const command = (name, ...args) => h.send({ type: 'command', id: 'instance.' + name, args });
  command('start', 'One');
  const first = await h.next('taskConfirm');
  command('start', 'Two');
  const second = await h.next('taskConfirm');
  assert.notEqual(first.run, second.run);
  assert.equal(first.definition, second.definition);
  for (const [review, name] of [[second, 'Two'], [first, 'One']]) {
    h.result(review, true);
    await next(h, 'started', review.run);
    assert.equal((await next(h, 'output', review.run)).text.trim(), name);
  }
  command('list');
  assert.deepEqual(await h.message(), ['Two', 'One']);
  command('stop', 'Two');
  assert.ok((await next(h, 'ended', second.run)).cancelled);
  command('list');
  assert.deepEqual(await h.message(), ['One']);
  command('stop', 'Two');
  command('stop', 'One');
  assert.ok((await next(h, 'ended', first.run)).cancelled);
  command('list');
  assert.deepEqual(await h.message(), []);
  // Identical launch metadata does not imply interchangeable JS callbacks.
  for (const [origin, label] of [[first, 'One'], [second, 'Two'], [first, 'One']]) {
    control(h, 'rerun', origin.run);
    const replay = await h.next('taskConfirm');
    assert.notEqual(replay.run, origin.run);
    h.result(replay, true);
    await next(h, 'started', replay.run);
    assert.equal((await next(h, 'output', replay.run)).text.trim(), label);
    control(h, 'stop', replay.run);
    assert.ok((await next(h, 'ended', replay.run)).cancelled);
  }
  await h.stop();
});

test('a custom task that waits for another one still runs when its provider goes', async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({ version: '2.0.0', tasks: [
    { label: 'gate', type: 'own', part: 'gate' }, { label: 'target', type: 'own', part: 'target', dependsOn: 'gate' },
  ] }));
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'waiting', publisher: 'test', version: '1.0.0', engines: { vscode: '^1.100.0' }, main: './index.cjs',
    activationEvents: ['*'], contributes: {
      commands: ['go', 'open'].map(command => ({ command: 'waiting.' + command, title: command })),
      taskDefinitions: [{ type: 'own', properties: { part: { type: 'string' } } }],
    },
  }));
  function activate() {
    const v = require('vscode');
    const gate = new v.EventEmitter(), calls = [];
    const tell = value => v.window.showInformationMessage(JSON.stringify(value));
    const pty = part => new v.CustomExecution(async () => {
      calls.push(part);
      const output = new v.EventEmitter(), closed = new v.EventEmitter();
      gate.event(() => closed.fire(0));
      return { onDidWrite: output.event, onDidClose: closed.event, close() { },
        open() {
          output.fire(part + ' opened\n');
          if (part === 'target') closed.fire(0);
          else tell(calls);
        } };
    });
    const list = ['gate', 'target'].map(part => new v.Task({ type: 'own', part }, v.TaskScope.Workspace, part, 'own', pty(part)));
    const provider = v.tasks.registerTaskProvider('own', { provideTasks: () => list, resolveTask: () => undefined });
    v.commands.registerCommand('waiting.go', async () => {
      provider.dispose();
      await v.tasks.fetchTasks({ type: 'own' });
      gate.fire();
    });
  }
  writeFileSync(join(p.dir, 'index.cjs'), 'exports.activate = ' + activate.toString());
  const h = await launch(t, p, p.dir);
  run(h, 'target');
  for (const name of ['gate', 'target']) {
    const review = await h.next('taskConfirm');
    assert.equal(review.name, name);
    h.result(review, true);
  }
  assert.deepEqual(await h.message(), ['gate']);
  h.send({ type: 'command', id: 'waiting.go', args: [] });
  let text = '';
  for (;;) {
    const { event } = await h.next('task');
    if (event.op === 'output') text += event.text;
    if (event.op !== 'ended') continue;
    assert.equal(event.error, undefined);
    break;
  }
  assert.match(text, /target opened/);
  await h.stop();
});

test('Show Running Tasks picks an exact live run and its later Rerun only refreshes that original task', async t => {
  const { h, configure, review, start, finish } = await setup(t, [{ label: 'A' }, { label: 'B' }]);
  const a = await start(await review('A'));
  const b = await start(await review('B'));
  h.command('workbench.action.tasks.showTasks');
  const picker = await h.next('pick');
  assert.equal(picker.title, 'Show Running Tasks');
  h.result(picker, picker.items.find(item => item.label === 'B').handle);
  await next(h, 'reveal', b.run);
  await finish(a, false);
  h.command('workbench.action.tasks.showTasks');
  await next(h, 'reveal', b.run);
  await finish(b, false);
  configure([{ label: 'A', args: ['A edited'] }, { label: 'B', args: ['B edited'] }]);
  control(h, 'rerun', 'expired');
  control(h, 'rerun', a.run);
  const reviewA = await h.next('taskConfirm');
  assert.equal(reviewA.command.at(-1), 'A edited');
  h.result(reviewA, false, false);
  control(h, 'rerun');
  const reviewB = await h.next('taskConfirm');
  assert.equal(reviewB.command.at(-1), 'B edited');
  h.result(reviewB, false, false);
  await h.stop();
});
