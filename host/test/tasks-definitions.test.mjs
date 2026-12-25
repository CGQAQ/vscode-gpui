import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const activate = () => {
  const v = require('vscode');
  const nest = (wood, more) => new v.Task({ type: 'nest', wood, ...more }, v.workspace.workspaceFolders[0], wood + ' nest', 'birds',
    new v.ProcessExecution(process.execPath, ['-e', 'console.log(process.env.WOOD, process.env.COLOR)'], { env: { WOOD: wood } }));
  v.tasks.registerTaskProvider('nest', { provideTasks: () => [nest('oak', { secret: 1 }), nest('fir'),
    new v.Task({ type: 'wing' }, v.TaskScope.Workspace, 'No feathers', 'birds', new v.ShellExecution('echo'))] });
  v.commands.registerCommand('nest.quote', () => {
    // Only these quotes make a text for Node.js of the argument.
    const shell = { executable: process.execPath, shellArgs: ['-p'], shellQuoting: { strong: '`' } };
    const run = new v.ShellExecution('String', [{ value: 'from a node', quoting: v.ShellQuoting.Strong }], shell);
    return v.tasks.executeTask(new v.Task({ type: 'nest', wood: 'ash', size: 1 }, v.TaskScope.Workspace, 'Quote', 'birds', run));
  });
  v.commands.registerCommand('nest.list', async () => {
    const tasks = await v.tasks.fetchTasks();
    v.window.showInformationMessage(JSON.stringify(tasks.map(({ name, definition, group }) => [name, definition, group?.id])));
  });
};

async function start(t, tasks, activation = activate) {
  const p = project(t), extension = join(p.dir, 'nests');
  mkdirSync(extension);
  writeFileSync(join(extension, 'package.json'), JSON.stringify({
    publisher: 'gpui', name: 'nests', version: '1.0.0', engines: { vscode: '^1.80.0' }, main: './extension.cjs', activationEvents: ['*'],
    contributes: { commands: [{ command: 'nest.list', title: 'List' }, { command: 'nest.quote', title: 'Quote' }], taskDefinitions: [
      { type: 'nest', required: ['wood', 'size'], properties: { wood: { type: 'string' }, size: { type: 'number' }, color: { type: 'string' } } },
      { type: 'wing', required: ['feathers'], properties: { feathers: { type: 'array' } } }, { required: [] },
    ] },
  }));
  writeFileSync(join(extension, 'extension.cjs'), 'exports.activate = ' + activation);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({ version: '2.0.0', tasks }));
  return launch(t, p, extension);
}

test('tasks have the properties that their extension declares, and tasks without a needed one are left out', async t => {
  const h = await start(t, [{ label: 'Mine', type: 'nest', wood: 'elm', other: true }, { type: 'wing' }]);
  const logs = [], warnings = [];
  h.command('nest.list');
  let reply;
  while (!reply) {
    const next = await h.next('task', 'message');
    if (next.level === 'warn') warnings.push(next.text); else if (next.type === 'message') reply = JSON.parse(next.text); else if (next.event.op === 'log') logs.push(next.event.text);
  }
  assert.deepEqual(reply, [['oak nest', { type: 'nest', wood: 'oak', size: 0 }, null], ['fir nest', { type: 'nest', wood: 'fir', size: 0 }, null]]
    .toSpliced(0, 0, ['Mine', { type: 'nest', wood: 'elm', size: 0 }, null]));
  assert.match(warnings[0], /tasks\.json: Error: the task identifier .* is missing the required property 'feathers'\. The task identifier will be ignored\.$/);
  assert.equal(logs.filter(text => text.includes("required property 'feathers'")).length, 1);
  assert.equal(logs.filter(text => text.includes('without a `type`')).length, 1);
  await h.stop();
});

test('a shell of an extension has its own quotes', async t => {
  const h = await start(t, []);
  h.command('nest.quote');
  const confirm = await h.next('taskConfirm');
  assert.deepEqual(confirm.command.slice(1), ['-p', 'String `from a node`']);
  h.result(confirm, true);
  let output = '';
  for (;;) {
    const { event } = await h.next('task');
    if (event.op === 'ended') break;
    output += event.text ?? '';
  }
  assert.match(output, /from a node/);
  await h.stop();
});

test('tasks.json changes a task of an extension that can only list its tasks', async t => {
  const h = await start(t, [{ type: 'nest', wood: 'oak', group: 'build', options: { env: { COLOR: 'green' } } }]);
  h.command('nest.list');
  const text = await h.message();
  assert.deepEqual(text.map(([name, , group]) => [name, group]), [['oak nest', 'build'], ['fir nest', null]]);
  h.send({ type: 'task', op: 'pick', group: 'build' });
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(item => item.label), ['birds: oak nest']);
  h.result(pick, pick.items[0].handle);
  const confirm = await h.next('taskConfirm');
  assert.deepEqual(confirm.environment.toSorted(), ['COLOR', 'WOOD']);
  h.result(confirm, true);
  let output = '';
  for (;;) {
    const { event } = await h.next('task');
    if (event.op === 'ended') break;
    output += event.text ?? '';
  }
  assert.match(output, /oak green/);
  await h.stop();
});

test('an extension that never lists its tasks does not hide those of others', async t => {
  const h = await start(t, [], () => {
    const v = require('vscode');
    v.tasks.registerTaskProvider('nest', { provideTasks: () => new Promise(() => {}) });
    v.tasks.registerTaskProvider('wing', { provideTasks: () => [
      new v.Task({ type: 'wing', feathers: [1] }, v.TaskScope.Workspace, 'Fly', 'birds', new v.ShellExecution('echo'))] });
    v.commands.registerCommand('nest.list', async () => v.window.showInformationMessage(JSON.stringify((await v.tasks.fetchTasks()).map(task => task.name))));
  });
  h.command('nest.list');
  while (!/"nest" tasks takes too long/.test((await h.next('task')).event.text));
  assert.deepEqual(await h.message(), ['Fly']);
  await h.stop();
});
