import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const task = (label, message, fields) => ({
  label, type: 'process', command: process.execPath, args: ['-e', 'console.log(process.argv[1])', message], ...fields,
});

function setup(t, own, tasks, env) {
  const p = project(t);
  p.env = env;
  for (const [dir, list] of [[join(p.dir, 'state'), own], [join(p.root, '.vscode'), tasks]]) {
    mkdirSync(dir);
    if (list) writeFileSync(join(dir, 'tasks.json'), typeof list === 'string' ? list : JSON.stringify({ version: '2.0.0', tasks: list }));
  }
  return p;
}

async function event(h, op) {
  const { event } = await h.next('task');
  assert.equal(event.op, op);
  return event;
}

async function reviews(h) {
  const names = [];
  for (;;) {
    const review = await h.next('taskConfirm');
    names.push(review.command.at(-1));
    h.result(review, review.more, review.more);
    if (!review.more) return names;
  }
}

test('another profile brings its own tasks and snippets', async t => {
  const p = setup(t, [task('Usual', 'usual')]);
  const own = join(p.dir, 'own');
  const save = (dir, name, data) => {
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, name), JSON.stringify(data));
  };
  save(join(p.dir, 'state', 'snippets'), 'rust.json', { Usual: { body: 'usual' } });
  save(join(own, 'snippets'), 'rust.json', { Mine: { body: 'mine' } });
  save(own, 'tasks.json', { version: '2.0.0', tasks: [task('Mine', 'mine')] });
  p.env = { CODE_GPUI_USER_SNIPPETS: join(own, 'snippets'), CODE_GPUI_USER_TASKS: join(own, 'tasks.json') };
  const h = await launch(t, p);
  h.send({ type: 'document', path: p.path, version: 1, languageId: 'rust', explicitLanguage: true, text: '', active: true, dirty: false });
  for (const id of ['workbench.action.tasks.runTask', 'editor.action.insertSnippet']) {
    h.command(id);
    const pick = await h.next('pick');
    assert.deepEqual(pick.items.map(item => item.label), ['Mine'], id);
    h.result(pick, null, false);
  }
  await h.stop();
});

test('tasks of the user run in every folder and leave names and defaults to the workspace', async t => {
  const isDefault = kind => ({ group: { kind, isDefault: true } });
  const p = setup(t, [
    task('Lint', 'my lint', isDefault('build')), task('Prepare', 'my prepare'),
    task('All', 'my all', { dependsOn: 'Prepare', ...isDefault('test') }),
    task('Start', 'my start', { runOptions: { runOn: 'folderOpen' } }),
  ], [task('Prepare', 'its prepare'), task('Build', 'its build', { dependsOn: 'Prepare', ...isDefault('build') })]);
  const h = await launch(t, p);
  h.command('workbench.action.tasks.runTask');
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(item => [item.label, item.description]), [
    ['All', 'User'], ['Build', undefined], ['Lint', 'User'], ['Prepare', undefined], ['Prepare', 'User'], ['Start', 'User'],
  ]);
  h.result(pick, pick.items[2].handle);
  const review = await h.next('taskConfirm');
  assert.deepEqual([review.source, review.cwd], ['User', p.root]);
  h.result(review, false, false);
  h.command('workbench.action.tasks.build');
  assert.deepEqual(await reviews(h), ['its prepare', 'its build']);
  h.command('workbench.action.tasks.test');
  assert.deepEqual(await reviews(h), ['my prepare', 'my all']);
  await h.stop();
});

test('clean and rebuild run the tasks of their groups, and a broken file is in the log', async t => {
  const p = setup(t, '{ "tasks": [', [
    task('Sweep', 'swept', { group: 'clean' }), task('Again', 'one', { group: 'rebuild' }), task('Afresh', 'two', { group: 'rebuild' }),
  ]);
  const h = await launch(t, p);
  h.command('workbench.action.tasks.clean');
  const { level, text } = await event(h, 'log');
  assert.equal(level, 'warning');
  assert.match(text, /state.tasks\.json: Invalid JSONC$/);
  const only = await h.next('pick');
  assert.deepEqual(only.items.map(item => item.label), ['Sweep']);
  h.result(only, only.items[0].handle);
  assert.deepEqual(await reviews(h), ['swept']);
  h.command('workbench.action.tasks.rebuild');
  assert.deepEqual((await h.next('pick')).items.map(item => item.label), ['Afresh', 'Again']);
  await h.stop();
});

test('a terminal of a group runs the whole group again', async t => {
  const p = setup(t, undefined, [task('Prepare', 'first'), task('All', 'second', { dependsOn: 'Prepare' })], { CODE_GPUI_TASK_TERMINALS: '1' });
  const h = await launch(t, p);
  h.send({ type: 'command', id: 'workbench.action.tasks.runTask', args: ['All'] });
  for (const name of ['Prepare', 'All']) {
    const review = await h.next('taskConfirm');
    assert.equal(review.name, name);
    h.result(review, true);
  }
  const ids = [];
  while (ids.length < 2) {
    const { event } = await h.next('terminal');
    if (event.op !== 'open') continue;
    ids.push(event.id);
    h.send({ type: 'terminal', id: event.id, op: 'exit', code: 0 });
  }
  while ((await h.next('task')).event.op !== 'ended') { /* output */ }
  for (const terminal of ids) {
    h.send({ type: 'task', op: 'rerunTerminal', terminal });
    const review = await h.next('taskConfirm');
    assert.deepEqual([review.name, review.more], ['Prepare', true]);
    h.result(review, false, false);
  }
  await h.stop();
});

test('a terminal knows its task while it runs and after it ended', async t => {
  const p = setup(t, undefined, [task('One', 'first'), task('Two', 'second')], { CODE_GPUI_TASK_TERMINALS: '1' });
  const h = await launch(t, p);
  const next = async op => {
    for (;;) {
      const { event } = await h.next('terminal');
      if (event.op === op) return event;
    }
  };
  const approve = async name => {
    const review = await h.next('taskConfirm');
    assert.equal(review.name, name);
    h.result(review, true);
    await event(h, 'started');
    return (await next('open')).id;
  };
  h.send({ type: 'command', id: 'workbench.action.tasks.runTask', args: ['One'] });
  const first = await approve('One');
  h.send({ type: 'command', id: 'workbench.action.tasks.runTask', args: ['Two'] });
  const second = await approve('Two');
  const exit = async (id, code) => {
    h.send({ type: 'terminal', id, op: 'exit', code });
    return event(h, 'ended');
  };
  await exit(first, 0);
  // The last task is another one.
  h.send({ type: 'task', op: 'rerunTerminal', terminal: first });
  const again = await approve('One');
  assert.notEqual(again, first);
  // A running task ends first.
  h.send({ type: 'task', op: 'rerunTerminal', terminal: second });
  assert.equal((await next('stopTask')).id, second);
  assert.equal((await exit(second, 1)).cancelled, true);
  await approve('Two');
  h.send({ type: 'task', op: 'rerunTerminal', terminal: 999 });
  assert.match((await h.next('message')).text, /cannot run again/);
});
