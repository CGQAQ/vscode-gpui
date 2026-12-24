import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const processTask = (label, message, fields = {}) => ({
  label, type: 'process', command: process.execPath, args: ['-e', 'console.log(process.argv[1])', message], ...fields,
});
function configure(root, tasks, inputs = []) {
  mkdirSync(join(root, '.vscode'), { recursive: true });
  writeFileSync(join(root, '.vscode/tasks.json'), JSON.stringify({ tasks, inputs }));
}

async function finish(h, approved) {
  h.result(approved, true);
  let output = '';
  for (;;) {
    const { event } = await h.next('task');
    if (event.op === 'ended') {
      assert.equal(event.code, 0, event.error);
      return output.trim();
    }
    if (event.op === 'output') output += event.text;
  }
}

const run = (h, arg) => h.send({ type: 'command', id: 'workbench.action.tasks.runTask', args: [arg] });
const repeat = h => h.command('workbench.action.tasks.reRunTask');

test('repeat fetches a new graph and asks for inputs and approvals again, even after declining a rerun', async t => {
  const p = project(t);
  const configureBuild = (name, deps = []) => configure(p.root, [
    ...deps, processTask('Build', name + ' ${input:target}', { dependsOn: deps.map(d => d.label) }),
  ], [{ id: 'target', type: 'promptString', description: 'Target' }]);
  configureBuild('initial');
  const h = await launch(t, p);
  run(h, { type: 'process', task: 'Build' });
  h.result(await h.next('pick'), 'A');
  const first = await h.next('taskConfirm');
  assert.equal(first.command.at(-1), 'initial A');
  assert.equal(await finish(h, first), 'initial A');
  configureBuild('edited', [processTask('Prepare', 'Ready')]);
  repeat(h);
  const input = await h.next('pick');
  assert.equal(input.initialValue, 'A');
  h.result(input, 'B');
  const declined = await h.next('taskConfirm');
  assert.equal(declined.name, 'Prepare');
  h.result(declined, false, false);
  h.send({ type: 'task', op: 'rerun' });
  h.result(await h.next('pick'), 'C');
  const prepare = await h.next('taskConfirm');
  assert.equal(prepare.total, 2);
  h.result(prepare, true);
  const next = await h.next('taskConfirm');
  assert.equal(next.command.at(-1), 'edited C');
  assert.match(await finish(h, next), /Ready[\s\S]*edited C/);
  await h.stop();
});

test('a task can run again with the values of the last time until its command changes', async t => {
  const p = project(t);
  const inputs = [{ id: 'target', type: 'promptString', password: true }];
  const once = message => configure(p.root, [processTask('Build', message + ' ${input:target}', { runOptions: { reevaluateOnRerun: false } })], inputs);
  once('first');
  const h = await launch(t, p);
  run(h, 'Build');
  h.result(await h.next('pick'), 'secret');
  assert.equal(await finish(h, await h.next('taskConfirm')), 'first secret');
  repeat(h);
  const again = await h.next('taskConfirm');
  assert.equal(again.command.at(-1), 'first ${input:target}');
  assert.equal(await finish(h, again), 'first secret');
  once('second');
  repeat(h);
  h.result(await h.next('pick'), 'other');
  assert.equal(await finish(h, await h.next('taskConfirm')), 'second other');
  await h.stop();
});

test('rerun never crosses folders and an empty history falls back to the task picker', async t => {
  const p = project(t);
  const library = join(p.dir, 'library');
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify([{ name: 'App', path: p.root }, { name: 'Lib', path: library }]) };
  configure(p.root, [processTask('Build', 'App')]);
  configure(library, [processTask('Build', 'Lib')]);
  const h = await launch(t, p);
  repeat(h);
  const picker = await h.next('pick');
  const lib = picker.items.find(item => item.description.startsWith('Lib'));
  h.result(picker, lib.handle);
  assert.equal(await finish(h, await h.next('taskConfirm')), 'Lib');
  configure(library, [processTask('Build', 'Edited')]);
  repeat(h);
  const confirm = await h.next('taskConfirm');
  assert.equal(confirm.cwd, library);
  assert.equal(await finish(h, confirm), 'Edited');
  configure(library, []);
  repeat(h);
  assert.match((await h.next('message')).text, /original workspace folder/);
  await h.stop();
});

test('provider identifiers match nested values and a missing task never selects its same-name sibling', async t => {
  const p = project(t);
  const fixture = join(p.dir, 'provider');
  mkdirSync(fixture);
  writeFileSync(join(fixture, 'package.json'), JSON.stringify({
    name: 'provider', publisher: 'gpui', version: '1.0.0', engines: { vscode: '^1.80.0' },
    main: './extension.cjs', activationEvents: ['onTaskType:sample-build'],
    contributes: { taskDefinitions: [{ type: 'sample-build' }] },
  }));
  writeFileSync(join(fixture, 'extension.cjs'), `
    const v = require('vscode');
    let generation = 0;
    exports.activate = () => v.tasks.registerTaskProvider('sample-build', {
      provideTasks() {
        generation++;
        const paths = generation < 3 ? ['a', 'b'] : ['b'];
        return paths.map(path => new v.Task(
          { type: 'sample-build', target: { paths: [path], mode: 'debug' } },
          v.workspace.workspaceFolders[0], 'Build', 'Sample',
          new v.ProcessExecution(process.execPath, ['-e', 'console.log(process.argv[1])', path + generation])));
      },
    });`);
  const h = await launch(t, p, fixture);
  run(h, { type: 'sample-build', target: { mode: 'debug', paths: ['a'] } });
  assert.equal(await finish(h, await h.next('taskConfirm')), 'a1');
  repeat(h);
  assert.equal(await finish(h, await h.next('taskConfirm')), 'a2');
  repeat(h);
  assert.match((await h.next('message')).text, /original workspace folder/);
  await h.stop();
});

test('terminateAll stops a running task even when its label differs', async t => {
  const p = project(t);
  configure(p.root, [processTask('Watch', '', { args: ['-e', 'console.log("ready"); setInterval(() => {}, 1000)'] })]);
  const h = await launch(t, p);
  run(h, 'Watch');
  h.result(await h.next('taskConfirm'), true);
  assert.equal((await h.next('task')).event.op, 'started');
  assert.match((await h.next('task')).event.text, /ready/);
  h.send({ type: 'command', id: 'workbench.action.tasks.terminate', args: ['terminateAll'] });
  assert.equal((await h.next('task')).event.cancelled, true);
  await h.stop();
});

test('restart joins the previous run before review and ignores duplicate requests', async t => {
  const p = project(t);
  configure(p.root, [processTask('Watch', '', { args: ['-e', 'console.log("watch ready"); setInterval(() => {}, 1000)'] })]);
  const h = await launch(t, p);
  run(h, 'Watch');
  h.result(await h.next('taskConfirm'), true);
  assert.equal((await h.next('task')).event.repeatable, true);
  assert.match((await h.next('task')).event.text, /watch ready/);
  configure(p.root, [processTask('Watch', 'new')]);
  h.send({ type: 'task', op: 'restart' });
  h.command('workbench.action.tasks.restartTask');
  const ended = (await h.next('task')).event;
  assert.equal(ended.cancelled, true);
  const review = await h.next('taskConfirm');
  assert.equal(review.command.at(-1), 'new');
  assert.equal(await finish(h, review), 'new');
  h.command('workbench.action.tasks.showTasks');
  assert.equal((await h.next('task')).event.op, 'reveal');
  await h.stop();
});
