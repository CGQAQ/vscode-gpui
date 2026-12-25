import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { finishedText, isLong, taskEvents } from '../src/tasks/events.mjs';
import { launch, project } from './helpers.mjs';

const RUN = 'workbench.action.tasks.runTask';
const ANSWERS = ['Continue without scanning the task output', 'Never scan the task output for this task',
  'Never scan the task output for process tasks', 'Learn more about scanning the task output'];

const task = (label, more) => ({ label, type: 'process', command: process.execPath, args: ['-e', `console.log('${label} ran')`], ...more });
const birds = {
  name: 'birds', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: './index.cjs',
  contributes: {
    taskDefinitions: [{ type: 'nest', required: ['wood'], properties: { wood: { type: 'string' } } }, { type: 'egg' }],
    configuration: { properties: { 'nest.autoDetect': { type: 'string', default: 'off' } } },
    commands: [{ command: 'birds.settings', title: 'Settings' }],
  },
};
const activate = context => {
  const v = require('vscode');
  require('node:fs').writeFileSync(require('node:path').join(__dirname, 'awake'), '');
  const nest = (wood, folder) => {
    const made = new v.Task({ type: 'nest', wood }, folder, wood, 'nest', new v.ProcessExecution(process.execPath, ['-e', `console.log('${wood} nest')`]));
    made.detail = 'Built of ' + wood;
    return made;
  };
  context.subscriptions.push(v.tasks.registerTaskProvider('nest', {
    provideTasks: () => ['oak', 'fir'].map(wood => nest(wood, v.workspace.workspaceFolders[0])),
    resolveTask: task => nest(task.definition.wood, task.scope),
  }), v.commands.registerCommand('birds.settings', () => {
    const task = v.workspace.getConfiguration('task');
    v.window.showInformationMessage(JSON.stringify(['autoDetect', 'saveBeforeRun', 'problemMatchers.neverPrompt', 'quickOpen.detail',
      'quickOpen.history', 'quickOpen.skip', 'quickOpen.showAll', 'notifyWindowOnTaskCompletion', 'verboseLogging'].map(key => task.inspect(key).defaultValue)));
  }));
};

/** A folder with tasks, settings and an extension whose tasks nobody asked for yet. */
function setup(t, tasks, settings, more) {
  const p = Object.assign(project(t), more);
  const write = (path, value) => {
    mkdirSync(join(path, '..'), { recursive: true });
    writeFileSync(path, typeof value === 'string' ? value : JSON.stringify(value));
  };
  p.file = join(p.root, '.vscode', 'tasks.json');
  p.settings = join(p.dir, 'state', 'settings.json');
  if (tasks) write(p.file, typeof tasks === 'string' ? tasks : { version: '2.0.0', tasks });
  if (settings) write(p.settings, settings);
  write(join(p.dir, 'birds', 'package.json'), birds);
  write(join(p.dir, 'birds', 'index.cjs'), 'exports.activate = ' + activate);
  p.isAwake = () => existsSync(join(p.dir, 'birds', 'awake'));
  p.start = async () => {
    const h = await launch(t, p, join(p.dir, 'birds'));
    h.press = (list, label, tip) => {
      const row = list.items.find(row => row.label === label), button = row.buttons.find(button => button.tooltip === tip);
      assert.ok(button, tip + ' in ' + JSON.stringify(row));
      h.send({ type: 'quickInput', ...list.options.live, action: 'button', item: row.handle, handle: button.handle });
    };
    /** Runs what was chosen, and gives its output. */
    h.finish = async () => {
      h.result(await h.next('taskConfirm'), true);
      let output = '';
      for (;;) {
        const { event } = await h.next('task');
        if (event.op === 'output') output += event.text;
        if (event.op === 'ended') return output.trim();
      }
    };
    /** Opens the file with the tasks as the app does it, and gives the first and the last line of the selection. */
    h.shown = async () => {
      const open = await h.next('open');
      assert.equal(open.path, p.file);
      h.send({ type: 'document', path: p.file, version: ++version, languageId: 'jsonc', explicitLanguage: true, text: readFileSync(p.file, 'utf8'), active: true, dirty: false });
      h.result(open);
      const { path, anchor, activePosition } = await h.next('selection');
      assert.equal(path, p.file);
      h.send({ type: 'close', path });
      return [anchor.line, activePosition.line];
    };
    return h;
  };
  let version = 0;
  return p;
}
const names = list => list.items.map(({ group, label }) => [group, label]);

test('the list has the last tasks, those of the file and the kinds of the extensions, and starts only what somebody chooses', async t => {
  const p = setup(t, [task('Sweep', { detail: 'All rooms' }), task('Bake'), task('Secret', { hide: true }), { type: 'nest', wood: 'fir' }]);
  let h = await p.start();
  h.command(RUN);
  let list = await h.next('pick');
  assert.equal(list.placeholder, 'Select the task to run');
  const kinds = [['contributed', 'egg'], ['contributed', 'nest'], ['contributed', 'Show All Tasks...']];
  assert.deepEqual(names(list).toSorted(), [['configured', 'Bake'], ['configured', 'nest: fir'], ['configured', 'Sweep'], ...kinds].toSorted());
  assert.equal(list.items.find(row => row.label === 'Sweep').detail, 'All rooms');
  assert.equal(p.isAwake(), false);

  h.result(list, [list.items.find(row => row.label === 'nest').handle]);
  list = await h.rows();
  assert.equal(p.isAwake(), true);
  assert.deepEqual(list.items.map(row => row.label), ['nest: fir', 'nest: oak', 'Go back ↩', 'Nest task detection is turned off. Enable nest task detection...'].slice(0, list.items.length));
  h.result(list, [list.items.find(row => row.label === 'nest: oak').handle]);
  assert.equal(await h.finish(), 'oak nest');

  h.command(RUN);
  await h.take('egg');
  list = await h.rows();
  assert.deepEqual(list.items.map(row => row.label), ['No egg tasks found. Go back ↩']);
  h.result(list, [list.items[0].handle]);
  list = await h.next('pick');
  assert.deepEqual(names(list)[0], ['recently used', 'nest: oak']);
  h.result(list, [list.items.find(row => row.label === 'Sweep').handle]);
  assert.equal(await h.finish(), 'Sweep ran');
  await h.stop();

  // It is the same after another start, also without the extension.
  h = await p.start();
  h.command(RUN);
  list = await h.next('pick');
  assert.deepEqual(names(list).slice(0, 2), [['recently used', 'Sweep'], ['recently used', 'nest: oak']]);
  assert.equal(list.items[1].detail, 'Built of oak');
  h.press(list, 'Sweep', 'Remove Recently Used Task');
  list = await h.next('pick');
  assert.deepEqual(names(list)[0], ['recently used', 'nest: oak']);
  h.result(list, [list.items[0].handle]);
  assert.equal(await h.finish(), 'oak nest');
  await h.stop();
});

test('pinned tasks stay at the top, and the gear opens a task in its file', async t => {
  const p = setup(t, '{\n\t// Mine\n\t"tasks": [\n\t\t{ "label": "Bake", "type": "process", "command": "bake" },\n\t\t{ "label": "Sweep", "type": "process", "command": "sweep" }\n\t]\n}\n');
  const h = await p.start();
  h.command(RUN);
  let list = await h.next('pick');
  h.press(list, 'Sweep', 'Pin command');
  list = await h.next('pick');
  assert.deepEqual(names(list).slice(0, 3), [['pinned', 'Sweep'], ['configured', 'Bake'], ['configured', 'Sweep']]);
  h.press(list, 'Sweep', 'Pinned command');
  list = await h.next('pick');
  assert.deepEqual(names(list)[0], ['configured', 'Bake']);
  h.press(list, 'Sweep', 'Configure Task');
  assert.deepEqual(await h.shown(), [4, 4]);

  // A task of an extension comes into the file first. The entry before it gets a comma and lines of its own.
  h.command(RUN);
  await h.take('nest');
  list = await h.rows();
  h.press(list, 'nest: oak', 'Configure Task');
  assert.deepEqual(await h.shown(), [9, 15]);
  const text = readFileSync(p.file, 'utf8');
  assert.match(text, /^{\n\t\/\/ Mine\n\t"tasks": \[\n\t\t{ "label": "Bake", "type": "process", "command": "bake" },\n/);
  assert.deepEqual(JSON.parse(text.replace(/\/\/.*/, '')).tasks[2],
    { type: 'nest', wood: 'oak', problemMatcher: [], label: 'nest: oak', detail: 'Built of oak' });
  await h.stop();
});

test('settings make the list short, long or leave it out', async t => {
  const p = setup(t, [task('Only', { detail: 'One' })], { 'task.quickOpen.skip': true });
  let h = await p.start();
  h.command(RUN);
  assert.equal(await h.finish(), 'Only ran');
  h.command('birds.settings');
  assert.deepEqual(await h.message(), ['on', 'always', false, true, 30, false, false, 60000, false]);
  await h.stop();

  writeFileSync(p.settings, JSON.stringify({ 'task.quickOpen.showAll': true, 'task.quickOpen.detail': false }));
  h = await p.start();
  h.command(RUN);
  let list = await h.next('pick');
  assert.deepEqual(names(list), [['recently used tasks', 'Only'], ['detected tasks', 'nest: fir'], ['detected tasks', 'nest: oak']]);
  assert.ok(list.items.every(row => row.detail === undefined));
  await h.stop();

  writeFileSync(p.settings, JSON.stringify({ 'task.quickOpen.history': 0, 'task.autoDetect': 'off' }));
  h = await p.start();
  h.command(RUN);
  list = await h.next('pick');
  assert.deepEqual(names(list), [['configured', 'Only']]);
  await h.stop();
});

test('a task without an answer asks how to read its output, and the answer comes into its file', async t => {
  const text = '{\n\t// Mine\n\t"tasks": [\n\t\t' + JSON.stringify(task('Bake')) + ',\n\t\t' + JSON.stringify(task('Sweep')) + '\n\t]\n}\n';
  const p = setup(t, text, {}, { matchers: true });
  const h = await p.start();
  const ask = async label => {
    h.command(RUN);
    await h.take(label);
    const list = await h.next('pick');
    assert.deepEqual(list.items.slice(0, 4).map(row => row.label), ANSWERS);
    return list;
  };
  const read = () => JSON.parse(readFileSync(p.file, 'utf8').replace('// Mine', '')).tasks;
  const answer = (list, wanted) => h.result(list, [list.items.find(row => row.label === wanted).handle]);
  answer(await ask('Bake'), ANSWERS[0]);
  assert.equal(await h.finish(), 'Bake ran');
  assert.equal(readFileSync(p.file, 'utf8'), text);

  let list = await ask('Bake');
  assert.ok(list.items.some(row => row.label === 'Go problems' && row.description === '$go' && row.group === 'associate'));
  answer(list, 'tsc-watch');
  h.result(await h.next('taskConfirm'), true);
  assert.equal((await h.shown())[0], 3);
  assert.deepEqual([read()[0].problemMatcher, read()[0].isBackground], [['$tsc-watch'], true]);
  assert.match(readFileSync(p.file, 'utf8'), /^{\n\t\/\/ Mine\n/);

  answer(await ask('Sweep'), ANSWERS[1]);
  h.result(await h.next('taskConfirm'), false);
  await h.shown();
  assert.deepEqual(read()[1].problemMatcher, []);
  h.command(RUN);
  await h.take('Sweep');
  h.result(await h.next('taskConfirm'), false);

  writeFileSync(p.file, text);
  answer(await ask('Sweep'), ANSWERS[2]);
  h.result(await h.next('taskConfirm'), false);
  assert.deepEqual(JSON.parse(readFileSync(p.settings, 'utf8')), { 'task.problemMatchers.neverPrompt': { process: true } });
  h.command(RUN);
  await h.take('Sweep');
  assert.equal((await h.next('taskConfirm')).name, 'Sweep');
  await h.stop();
});

test('the answer also finds a task that is only for one system, and a file that is one task', async t => {
  const system = { win32: 'windows', darwin: 'osx' }[process.platform] ?? 'linux';
  const files = [[{ [system]: { tasks: [task('Bake')] } }, 'Bake', data => data[system].tasks[0]],
    [{ type: 'process', command: process.execPath, args: ['-e', ''] }, process.execPath, data => data]];
  for (const [file, label, read] of files) {
    const p = setup(t, JSON.stringify({ version: '2.0.0', ...file }), {}, { matchers: true });
    const h = await p.start();
    h.command(RUN);
    await h.take(label);
    const list = await h.next('pick');
    h.result(list, [list.items.find(row => row.label === 'Go problems').handle]);
    h.result(await h.next('taskConfirm'), false);
    await h.shown();
    assert.deepEqual(read(JSON.parse(readFileSync(p.file, 'utf8'))).problemMatcher, ['$go']);
    await h.stop();
  }
});

test('unsaved files are saved first, as the setting says', async t => {
  for (const [mode, answers] of [['always', [undefined]], ['never', [undefined]], ['prompt', ['&Save', "Do&n't Save"]]]) {
    const p = setup(t, [task('Bake')], { 'task.saveBeforeRun': mode });
    const h = await p.start();
    const doc = { type: 'document', path: p.path, version: 1, languageId: 'javascript', explicitLanguage: true, text: 'changed', active: true, dirty: true };
    h.send(doc);
    h.send({ type: 'tabs', active: 0, tabs: [{ id: p.path, path: p.path, title: 'test.js', dirty: true }], groups: [{ id: 1, active: 0, indices: [0] }] });
    for (const answer of answers) {
      h.command(RUN);
      await h.take('Bake');
      if (answer) {
        const question = await h.next('modalMessage');
        assert.equal(question.text, 'Save all editors?');
        assert.equal(question.detail, 'Do you want to save all editors before running the task?');
        const plain = text => text.replace(/&/g, '');
        h.result(question, question.buttons.find(({ label }) => plain(label) === plain(answer)).handle);
      }
      const saves = mode === 'always' || answer === '&Save';
      const event = await h.next('taskConfirm', 'saveRequest');
      assert.equal(event.type, saves ? 'saveRequest' : 'taskConfirm', mode + ' ' + answer);
      h.result(event, false);
      if (saves) h.result(await h.next('taskConfirm'), false);
    }
    await h.stop();
  }
});

test('the log has every step if somebody wants that, and a long task says that it is done', async t => {
  const p = setup(t, [task('Bake', { group: 'build' })], { 'task.verboseLogging': true, 'task.notifyWindowOnTaskCompletion': 0 });
  const h = await p.start();
  h.command(RUN);
  await h.take('Bake');
  h.result(await h.next('taskConfirm'), true);
  const log = [], told = [];
  for (;;) {
    const { event } = await h.next('task');
    if (event.op === 'log') log.push(event.text);
    if (event.op === 'finished') told.push(event.text);
    if (event.op === 'ended') break;
  }
  assert.deepEqual(log.map(text => text.replace('Task Event kind: ', '')),
    ['acquiredInput', 'start', 'active', 'changed', 'processStarted', 'problemMatcherStarted', 'changed', 'processEnded', 'inactive', 'problemMatcherEnded', 'end']);
  assert.deepEqual(told, ['Task "Bake" finished in 1s.']);
  await h.stop();
});

test('a notification names the time, and only the first end counts', () => {
  assert.equal(finishedText('Build', 125_400), 'Task "Build" finished in 2m 5s.');
  assert.equal(finishedText('Build', 120_000), 'Task "Build" finished in 2m.');
  assert.equal(finishedText('', 20), 'Task finished in 1s.');
  assert.deepEqual([[-1, 9e9], [0, 0], [60_000, 59_999], [60_000, 60_000]].map(([limit, ms]) => isLong(ms, limit)), [false, true, false, true]);
  let now = 0;
  const log = [], done = [];
  const tell = taskEvents({ log: text => log.push(text), finished: (task, ms) => done.push([task, ms]), now: () => now });
  const [watch, stopped] = ['Watch', 'Stopped'].map(task => ({ execution: { task } }));
  for (const [kind, time] of [['start', 10], ['inactive', 40], ['active', 60], ['processEnded', 90]]) {
    now = time;
    tell(watch, kind);
  }
  tell(stopped, 'start');
  stopped.cancelled = true;
  tell(stopped, 'processEnded');
  assert.deepEqual(done, [['Watch', 30]]);
  assert.equal(log[0], 'Task Event kind: start');
});
