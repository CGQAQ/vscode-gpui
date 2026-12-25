import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

function extension(p, name, manifest, activate) {
  const dir = join(p.dir, name);
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, 'package.json'), JSON.stringify({ name, publisher: 'local', version: '1.0.0',
    engines: { vscode: '^1.90.0' }, activationEvents: ['*'], main: 'test.cjs', ...manifest }));
  writeFileSync(join(dir, 'test.cjs'), "const v = require('vscode'); exports.activate = " + activate);
  return dir;
}

const giver = () => {
  const make = (n, scope = v.TaskScope.Workspace, more = {}) =>
    Object.assign(new v.Task({ type: 'giver', n }, scope, n, 'Giver', new v.ShellExecution('echo ' + n)), more);
  const main = Object.assign(new v.TaskGroup('build', 'Build'), { isDefault: true });
  v.tasks.registerTaskProvider('giver', { resolveTask: task => task, provideTasks: () => [
    make('main', undefined, { group: main }), make('own', undefined, { presentationOptions: { reveal: v.TaskRevealKind.Silent } }),
    make('global', v.TaskScope.Global), make('plain', undefined, { group: v.TaskGroup.Build }),
  ] });
};

const reader = context => {
  const place = ({ scope }) => typeof scope === 'number' ? scope : scope.name;
  const about = task => ({
    source: task.source, place: place(task), type: task.definition.type,
    group: task.group && [task.group.id, task.group.isDefault, task.group === v.TaskGroup.Build],
    look: [task.presentationOptions.reveal, task.presentationOptions.panel, task.presentationOptions.echo],
    again: task.runOptions.reevaluateOnRerun, cwd: task.execution?.options?.cwd ?? null,
  });
  const say = value => v.window.showInformationMessage(JSON.stringify(value));
  context.subscriptions.push(
    v.commands.registerCommand('reader.all', async filter =>
      say(Object.fromEntries((await v.tasks.fetchTasks(filter)).map(task => [task.name, about(task)])))),
    v.commands.registerCommand('reader.run', async name => {
      const started = new Promise(resolve => v.tasks.onDidStartTask(({ execution }) => resolve(about(execution.task))));
      await v.tasks.executeTask((await v.tasks.fetchTasks()).find(task => task.name === name));
      say(await started);
    }));
};

async function setup(t) {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  const echo = { type: 'shell', command: 'echo' };
  writeFileSync(join(p.root, '.vscode', 'tasks.json'), JSON.stringify({ version: '2.0.0', tasks: [
    { ...echo, label: 'default', group: { kind: 'build', isDefault: true }, presentation: { reveal: 'never', panel: 'dedicated' } },
    { ...echo, label: 'files', group: { kind: 'build', isDefault: '*.js' }, options: { cwd: '/' } },
    { ...echo, label: 'hidden', hide: true, runOptions: { reevaluateOnRerun: false } },
    { label: 'both', dependsOn: ['default', 'files'] },
    { type: 'giver', n: 'own', label: 'renamed', group: { kind: 'test', isDefault: true } },
  ] }));
  const commands = ['all', 'run'].map(name => ({ command: 'reader.' + name, title: name }));
  const types = [{ type: 'giver', properties: { n: { type: 'string' } } }];
  return launch(t, p, extension(p, 'giver', { contributes: { taskDefinitions: types } }, giver), extension(p, 'reader', { contributes: { commands } }, reader));
}

test('tasks of others have the place, the group and the options that Code - OSS gives them', async t => {
  const h = await setup(t);
  h.command('reader.all');
  const tasks = await h.message();
  const usual = { place: 'project', look: [1, 1, true], again: true, cwd: '${workspaceFolder}' };
  const inFile = { ...usual, source: 'Workspace', type: 'shell' }, given = { ...usual, source: 'Giver', type: 'giver' };
  assert.deepEqual(tasks, {
    default: { ...inFile, group: ['build', true, false], look: [3, 2, true] },
    files: { ...inFile, group: ['build', null, true], cwd: '/' },
    hidden: { ...inFile, again: false },
    both: { ...inFile, type: '$composite', look: [null, null, null], cwd: null },
    renamed: { ...given, source: 'Workspace', group: ['test', true, false], look: [2, 1, true] },
    main: { ...given, group: ['build', true, false] },
    global: { ...given, place: 1, cwd: null },
    plain: { ...given, group: ['build', null, true] },
  });
  h.send({ type: 'command', id: 'reader.all', args: [{ type: 'giver' }] });
  assert.deepEqual(Object.keys(await h.message()).sort(), ['global', 'main', 'plain', 'renamed']);
  await h.stop();
});

test('a task that starts looks like the one of the list', async t => {
  const h = await setup(t);
  h.send({ type: 'command', id: 'reader.run', args: ['files'] });
  const asked = await h.next('taskConfirm');
  assert.match(asked.source, /tasks\.json/);
  h.result(asked, true);
  const { source, group, place } = await h.message();
  assert.deepEqual([source, group, place], ['Workspace', ['build', null, true], 'project']);
  await h.stop();
});
