// Tasks, debugging and tests in a folder that an extension provides. Only
// extensions can start something for it, and no program of this computer.
import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const fixtures = ['test/provided-fixture', 'test/provided-tools-fixture'].map(path => resolve(path));
const TODAY = 'drawer:/notes/today.txt';

async function setup(t, folders = [{ uri: 'drawer:/', name: '/' }], granted = true) {
  const p = project(t);
  p.env = { CODE_GPUI_TASK_TERMINALS: '1', CODE_GPUI_WORKSPACE_FOLDERS: '[]', CODE_GPUI_RESTRICTED: JSON.stringify({ support: {}, inside: [], granted, folders }) };
  p.handle = event => event.type === 'provided';
  const h = await launch(t, p, ...fixtures);
  const command = (id, ...args) => h.send({ type: 'command', id, args });
  const put = (path, value) => command('drawers.change', path, typeof value === 'string' ? value : JSON.stringify(value));
  /** The other extension has done everything until now. */
  const settled = async () => { command('drawers.find'); await h.message(); };
  const op = async (type, wanted) => {
    for (;;) {
      const { event } = await h.next(type);
      if (event.op === wanted) return event;
    }
  };
  const until = async (kind, check = () => true) => {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === kind && check(update)) return update;
    }
  };
  return { h, command, put, settled, op, until, action: (action, data) => h.send({ type: 'debug', action, ...data }) };
}

test('extensions run tasks for the folder of another extension', async t => {
  const { h, put, op } = await setup(t);
  put('drawer:/.vscode/tasks.json', { version: '2.0.0', tasks: [
    { type: 'tools', label: 'Later', file: 'notes/later.txt', problemMatcher: '$tools' },
    { type: 'shell', label: 'Build', command: 'make', problemMatcher: [] },
  ] });
  const problems = async path => {
    for (;;) {
      const items = (await h.next('diagnostics')).items.filter(({ owner, path: found }) => owner === 'tools' && found === path);
      if (items.length) return items.map(({ message }) => message);
    }
  };
  // Nothing that a shell or a program would be is offered.
  const choose = async (labels, start) => {
    h.send({ type: 'task', op: 'pick' });
    for (const label of labels) {
      const { items } = await h.take(label);
      assert.ok(!items.some(({ label }) => /Build|shell/.test(label)), JSON.stringify(items.map(({ label }) => label)));
    }
    const confirm = await h.next('taskConfirm');
    assert.deepEqual([confirm.command, confirm.cwd], [[], '/']);
    h.result(confirm, start);
  };
  await choose(['Later'], true);
  const open = await op('terminal', 'open');
  assert.deepEqual([open.custom, open.task], [true, true]);
  assert.equal((await op('terminal', 'data')).text, 'notes/later.txt:1: Buy Paint\r\n');
  assert.deepEqual(await problems('drawer:/notes/later.txt'), ['Buy Paint']);
  assert.equal((await op('task', 'ended')).code, 0);
  await choose(['tools', 'tools: today'], true);
  assert.deepEqual(await problems(TODAY), ['Buy Milk', 'Buy Bread']);
  await op('task', 'ended');
  await h.stop();
});

test('an extension writes a terminal there, and starts no shell', async t => {
  const { h, command, op } = await setup(t);
  command('tools.terminal', false);
  assert.equal((await op('terminal', 'open')).custom, true);
  assert.equal((await op('terminal', 'data')).text, 'Nobody started a program.\r\n');
  command('tools.terminal', true);
  assert.equal((await h.told()).text, "Extensions can't start a shell in a virtual folder yet.");
  command('tools.terminal', true, { name: 'Named', shellPath: 'tool' });
  command('tools.terminal', false);
  assert.equal((await op('terminal', 'open')).custom, true);
  await h.stop(/Error: Extensions can't start a shell.*/g);
});

test('an extension debugs a file of the folder', async t => {
  const folder = 'drawer:/notes';
  const { h, put, settled, until, action } = await setup(t, [{ uri: folder, name: 'notes' }]);
  put(folder + '/.vscode/launch.json', { configurations: [
    { type: 'tools', request: 'launch', name: 'Shopping', program: '${workspaceFolder}/today.txt', relative: '${relativeFile}', around: '${fileWorkspaceFolder}', cwd: 'sub' },
    { type: 'tools', request: 'launch', name: 'Terminal', program: '${file}', console: true },
    { type: 'tools', request: 'launch', name: 'First', program: '${file}', preLaunchTask: 'Later' },
  ] });
  put(folder + '/.vscode/tasks.json', { version: '2.0.0', tasks: [{ type: 'tools', label: 'Later', file: 'later.txt', problemMatcher: [] }] });
  await settled();
  h.send({ type: 'document', active: true, path: TODAY, text: 'Milk\nBread\n', version: 1, dirty: false, languageId: 'plaintext' });
  const start = name => action('start', { wanted: { name, folder }, file: TODAY });
  const says = text => until('output', ({ text: found }) => found.includes(text));
  const ends = () => until('state', ({ status }) => status === 'idle');
  action('launch');
  assert.deepEqual((await until('launch', ({ launch }) => launch)).launch, { name: 'Shopping', folder, type: 'tools' });
  action('points', { added: [{ id: 'one', path: TODAY, line: 2 }] });
  start('Shopping');
  await until('points', ({ points }) => points[0]?.verified);
  const line = await says('Line 2 is Bread.');
  assert.deepEqual(line.source, { name: 'today.txt', path: TODAY, line: 2, column: 1 });
  const { frames, context } = await until('stack');
  assert.deepEqual(frames.map(({ path, line }) => [path, line]), [[TODAY, 2]]);
  assert.equal((await until('variables', ({ parent }) => parent === 1)).items[0].value, 'Bread');
  for (const [name, value] of [['program', '/notes/today.txt'], ['relative', 'today.txt'], ['around', '/notes'], ['cwd', 'sub'], ['folder', folder]]) {
    action('repl', { expression: name, context });
    assert.equal((await until('output', ({ value }) => value)).text, JSON.stringify(value), name);
  }
  action('scripts', { value: true });
  const { sessions } = await until('scripts', ({ sessions }) => sessions[0]?.rows.length);
  assert.deepEqual(sessions[0].rows.map(({ parts, path }) => [parts, path]), [[['today.txt'], '/notes/today.txt']]);
  action('continue', { id: 1 });
  await ends();

  // Its terminal would be a shell of this computer.
  start('Terminal');
  await says("Terminal: false A debugger can't start a program in a terminal for a virtual folder yet.");
  action('stop');
  await ends();
  start('First');
  const confirm = await h.next('taskConfirm');
  assert.equal(JSON.parse(confirm.definition).file, 'later.txt');
  h.result(confirm, true);
  await says('Line 2 is Bread.');
  action('stop');
  await ends();
  await h.stop();
});

test('the file for configurations is in the folder', async t => {
  const { h, action, until } = await setup(t);
  action('configure');
  const shown = await h.next('open', 'pick');
  if (shown.type === 'pick') h.result(shown, shown.items.findIndex(({ label }) => label === 'Tools'));
  const event = shown.type === 'pick' ? await h.next('open') : shown;
  assert.equal(event.path, 'drawer:/.vscode/launch.json');
  assert.deepEqual((await until('launch', ({ launch }) => launch)).launch, { name: 'Read a File', folder: 'drawer:/', type: 'tools' });
  h.result(event, null, false);
  await h.stop(/Error: Cannot open .*/g);
});

test('tests of the folder run, fail and count', async t => {
  const { h, put } = await setup(t);
  const state = async check => {
    for (;;) {
      const { snapshot } = await h.next('testing');
      if (check(snapshot)) return snapshot;
    }
  };
  h.send({ type: 'testing', op: 'open' });
  const { items: [item] } = await state(({ items }) => items.length);
  assert.deepEqual([item.label, item.path, item.line], ['has bread', TODAY, 1]);
  h.command('testing.runAll');
  await state(({ items, running }) => !running && items[0].state === 'passed');
  put(TODAY, 'Milk\n');
  h.command('testing.runAll');
  await state(({ items, running }) => !running && items[0].state === 'failed');
  for (let place; !place;) {
    const { runs } = await h.next('testResults');
    place = runs.flatMap(run => run.tests.flatMap(test => test.messages.map(message => message.location?.path)))[0];
    if (place) assert.equal(place, TODAY);
  }
  h.command('testing.coverageAll');
  const { files: [file] } = await h.next('testCoverage');
  assert.deepEqual([file.path, file.covered, file.total], [TODAY, 1, 2]);
  h.send({ type: 'testing', op: 'coverageDetails', id: file.id, request: 1 });
  assert.deepEqual((await h.next('testCoverageDetails')).entries.map(({ count, start }) => [count, start.line]), [[1, 0], [0, 1]]);
  await h.stop();
});

test('an extension has changes of its own for the folder', async t => {
  const { h, command } = await setup(t);
  command('tools.changes');
  const until = async check => {
    for (;;) {
      const event = await h.next('scm');
      if (check(event.provider)) return event;
    }
  };
  const { handle, provider } = await until(({ groups, accept }) => groups.length && accept);
  const [group] = provider.groups, [row] = group.resources;
  assert.deepEqual([provider.root, row.path, row.name, row.folder], ['drawer:/', TODAY, 'today.txt', 'notes']);
  h.send({ type: 'scm', op: 'select', handle });
  const compare = async () => {
    h.send({ type: 'scm', op: 'resource', handle, group: group.handle, resource: row.handle });
    return h.next('diff');
  };
  const closed = await compare();
  assert.deepEqual([closed.title, closed.before, closed.after], ['today.txt (Changes)', 'Paint\n', 'Milk\nBread\n']);
  h.result(closed);
  // An open file has the text of its editor, and stays the same document.
  const text = 'Milk\nJam\n', file = { id: 'file', kind: 'text', title: 'today.txt', path: TODAY };
  h.send({ type: 'document', active: true, path: TODAY, text, version: 1, dirty: true, languageId: 'plaintext' });
  const show = tabs => h.send({ type: 'tabs', active: tabs.length - 1, tabs, groups: [{ id: 1, active: tabs.length - 1, indices: tabs.map((_, i) => i) }] });
  show([file]);
  const diff = await compare(), { original, modified, title } = diff;
  assert.deepEqual([original, modified, diff.after], ['drawer:/notes/later.txt', TODAY, text]);
  const tab = { id: 'review', kind: 'diff', title, original, modified, diffVersion: 5 };
  h.send({ type: 'diffDocument', tabId: tab.id, original, modified, version: 5, before: diff.before, text });
  show([file, tab]);
  h.result(diff);
  command('tools.texts');
  assert.equal((await h.message()).filter(uri => uri === TODAY).length, 1);
  const field = { handle, text: 'the jam', revision: provider.input.revision, commandVersion: provider.commandVersion };
  h.send({ type: 'scm', op: 'input', ...field });
  h.send({ type: 'scm', op: 'accept', ...field });
  assert.equal((await h.next('message')).text, 'Committed the jam.');
  await until(({ groups }) => !groups[0].resources.length);
  await h.stop();
});

test('nothing of it runs before the user trusts the folder', async t => {
  const { h } = await setup(t, undefined, false);
  assert.ok(!h.ready.extensions.some(({ id }) => id === 'test.tools'));
  h.send({ type: 'task', op: 'pick' });
  h.send({ type: 'debug', action: 'configure' });
  h.command('testing.runAll');
  assert.equal((await h.told()).text, "Extensions can't run tests in Restricted Mode.");
  assert.ok(!h.pendingTypes().some(type => ['pick', 'open', 'testing'].includes(type)));
  await h.stop(/Error: Extensions can't run tests.*/g);
});
