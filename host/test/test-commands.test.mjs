import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileUri, launch, project, testStates } from './helpers.mjs';

// One extension has the tests, and another runs commands by their names.
async function setup(t) {
  const p = project(t);
  p.math = join(p.root, 'math.test.js');
  p.texts = join(p.root, 'text.test.js');
  for (const path of [p.math, p.texts]) writeFileSync(path, 'line\n'.repeat(9));
  const caller = join(p.dir, 'caller');
  mkdirSync(caller);
  writeFileSync(join(caller, 'package.json'), JSON.stringify({
    name: 'caller', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'main.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(caller, 'main.cjs'), `
    const { commands, tests, TestRunProfileKind, TestTag, Uri, window } = require('vscode');
    exports.activate = context => {
      const say = value => window.showInformationMessage(JSON.stringify(value ?? null));
      const add = (id, run) => context.subscriptions.push(commands.registerCommand(id, run));
      add('call', async (id, ...args) => say(await commands.executeCommand(id, ...args)));
      add('callForFile', async (id, uri) => say(await commands.executeCommand(id, Uri.parse(uri))));
      add('known', async () => say((await commands.getCommands()).filter(id => id.startsWith('vscode.') && /test/i.test(id)).sort()));
      add('more', () => {
        const controller = tests.createTestController('more', 'More tests');
        const slow = new TestTag('slow');
        const item = controller.createTestItem('all', 'Everything', Uri.file(${JSON.stringify(p.root)}));
        const nowhere = controller.createTestItem('nowhere', 'Nowhere');
        nowhere.tags = [slow];
        controller.items.replace([item, nowhere]);
        const run = name => request => {
          const run = controller.createTestRun(request, name);
          for (const test of request.include) run.failed(test, []);
          run.end();
        };
        const fast = controller.createRunProfile('Zipped', TestRunProfileKind.Run, run('Zipped'), true);
        fast.configureHandler = () => say('configured');
        controller.createRunProfile('Checked', TestRunProfileKind.Run, run('Checked'), false);
        controller.createRunProfile('Slowly', TestRunProfileKind.Debug, run('Slowly'), true, slow);
        context.subscriptions.push(controller);
        say('added');
      });
      add('later', () => {
        const controller = tests.createTestController('later', 'Later tests');
        const group = controller.createTestItem('group', '\$(folder) Group', Uri.file(${JSON.stringify(p.root)}));
        group.canResolveChildren = true;
        controller.items.add(group);
        // It says that it is done, but the group is still busy.
        controller.resolveHandler = item => {
          if (!item) return;
          item.busy = true;
          setTimeout(() => {
            item.children.add(controller.createTestItem('found', '\$(beaker) found later', Uri.file(${JSON.stringify(p.path)})));
            item.busy = false;
          }, 300);
        };
        controller.createRunProfile('Later', TestRunProfileKind.Run, request => {
          const run = controller.createTestRun(request, 'Later');
          for (const test of request.include) run.passed(test);
          run.end();
        }, true);
        context.subscriptions.push(controller);
        say('added');
      });
      say('ready');
    };`);
  const h = await launch(t, p, 'test/test-results-fixture', caller);
  assert.equal(await h.message(), 'ready');
  for (;;) {
    const { id, status } = await h.next('extensionRuntime');
    if (id === 'gpui.test-results-fixture' && status === 'Active') break;
  }
  const call = (id, ...args) => h.send({ type: 'command', id: 'call', args: [id, ...args] });
  return { p, h, call, until: testStates(h) };
}
const id = (...parts) => parts.join('\0');
const Run = 2, Debug = 4;

test('tests run by their IDs, with one profile for each', async t => {
  const { h, call, until } = await setup(t);
  h.command('more');
  assert.equal(await h.message(), 'added');
  call('vscode.runTestsById', Run, id('results', 'math', 'adds'), id('results', 'text', 'trims'), 'nothing', id('more', 'all'));
  const { run, items } = await until(s => !s.running && s.historySize === 1);
  assert.equal(await h.message(), null);
  assert.deepEqual(run.tasks.map(task => task.name), ['Node tests', 'Zipped']);
  assert.deepEqual(run.tests.filter(test => test.states.some(state => state !== 'unset')).map(test => test.label).sort(),
    ['Everything', 'adds numbers', 'trims lines']);
  // Nobody opened the groups to find them.
  assert.ok(!items.some(item => item.label === 'adds numbers'));
  call('vscode.runTestsById', Debug, id('more', 'all'));
  assert.equal((await h.next('message')).text, 'No matching test profile found.');
  assert.equal(await h.message(), null);
  call('vscode.runTestsById', Debug, id('more', 'nowhere'));
  assert.deepEqual((await until(s => !s.running && s.historySize === 2)).run.tasks.map(task => task.name), ['Slowly']);
  assert.equal(await h.message(), null);
  await h.stop();
});

test('the tests of a file or a folder run, and the chosen profiles are known', async t => {
  const { p, h, call, until } = await setup(t);
  const ran = run => run.tests.filter(test => test.states[0] !== 'unset').map(test => test.label).sort();
  call('testing.run.uri', p.texts);
  const file = await until(s => !s.running && s.historySize === 1);
  assert.deepEqual(ran(file.run), ['joins lines', 'trims lines']);
  assert.equal(await h.message(), null);
  h.send({ type: 'command', id: 'callForFile', args: ['testing.debug.uri', fileUri(p.root)] });
  const folder = await until(s => !s.running && s.historySize === 2);
  assert.equal(ran(folder.run).length, 4);
  assert.deepEqual(folder.run.tasks.map(task => task.name), ['Debugged tests']);
  assert.equal(await h.message(), null);
  call('testing.run.uri', p.path);
  assert.equal((await h.next('message')).text, 'No tests found in the selected file or folder');
  assert.equal(await h.message(), null);
  call('testing.getSelectedProfiles');
  assert.deepEqual(await h.message(), [
    { controllerId: 'results', label: 'Run', kind: 1 }, { controllerId: 'results', label: 'Debug', kind: 2 }]);
  await h.stop();
});

test('a group that is busy is asked for its tests when it is done', async t => {
  const { p, h, call, until } = await setup(t);
  h.command('later');
  assert.equal(await h.message(), 'added');
  call('testing.run.uri', p.path);
  const { run, items } = await until(s => !s.running && s.historySize === 1);
  assert.deepEqual(run.tests.filter(test => test.states[0] === 'passed').map(test => test.label), ['found later']);
  // The names have icons.
  const { icons } = items.find(item => item.label === 'Group');
  assert.deepEqual(icons.map(({ at, iconId, gap }) => [at, iconId, gap]), [[0, 'folder', true]]);
  assert.equal(await h.message(), null);
  await h.stop();
});

test('extensions find tests by controller and file, and see the commands', async t => {
  const { p, h, call } = await setup(t);
  call('vscode.testing.getControllersWithTests');
  assert.deepEqual(await h.message(), ['results']);
  const inFile = async path => {
    h.send({ type: 'command', id: 'callForFile', args: ['vscode.testing.getTestsInFile', fileUri(path)] });
    return h.message();
  };
  assert.deepEqual(await inFile(p.math), [['results', 'math'], ['results', 'math', 'adds'], ['results', 'math', 'divides']]);
  assert.deepEqual(await inFile(p.path), []);
  h.command('known');
  const known = await h.message();
  for (const name of ['peekTestError', 'pickMultipleTestProfiles', 'pickTestProfile', 'revealTest', 'revealTestInExplorer',
    'runTestsById', 'testing.getControllersWithTests', 'testing.getTestsInFile']) assert.ok(known.includes('vscode.' + name), name);
  await h.stop();
});

test('a test is shown in its file and selected in the tree', async t => {
  const { p, h, call, until } = await setup(t);
  h.send({ type: 'testing', op: 'open' });
  await until(s => s.items.length === 2);
  const divides = id('results', 'math', 'divides');
  call('vscode.revealTest', divides, { openToSide: true, preserveFocus: true });
  assert.deepEqual(await h.next('revealTest'), { type: 'revealTest', id: divides, open: false, focus: false });
  const open = await until(s => s.items.length === 4);
  assert.equal(open.items[2].id, divides);
  const close = await h.next('nativeCommand');
  assert.equal(close.id, 'editor.closeTestPeek');
  h.result(close, null, false);
  const asked = await h.next('open');
  assert.deepEqual([asked.path, asked.column, asked.preserveFocus], [p.math, -2, true]);
  h.result(asked, null, false);
  await h.next('error');

  // A test of a folder shows the folder, and one without a place nothing.
  h.command('more');
  assert.equal(await h.message(), 'added');
  call('vscode.revealTest', id('more', 'all'));
  h.result(await h.next('nativeCommand'), null, false);
  const folder = await h.next('nativeCommand');
  assert.deepEqual([folder.id, folder.arg.fsPath], ['revealInExplorer', p.root]);
  h.result(folder, null);
  assert.equal(await h.message(), null);
  call('vscode.revealTest', id('more', 'nowhere'));
  assert.equal(await h.message(), null);
  assert.equal((await h.next('revealTest')).id, id('more', 'all'));

  call('_revealTestInExplorer', { extId: id('results', 'text', 'joins') }, true);
  assert.deepEqual(await h.next('revealTest'), { type: 'revealTest', id: id('results', 'text', 'joins'), open: true, focus: true });
  await until(s => s.items.some(item => item.label === 'joins lines'));
  await h.stop(/Error: Cannot open[^]*/);
});

test('a frame in the results of a test opens at its place', async t => {
  const { p, h } = await setup(t);
  const range = { startLineNumber: 1, startColumn: 2, endLineNumber: 1, endColumn: 4 };
  const uri = { scheme: 'file', path: decodeURIComponent(new URL(fileUri(p.path)).pathname) };
  h.send({ type: 'command', id: 'callStackWidget.goToFile', args: [{ uri, range }] });
  const open = await h.next('open');
  assert.equal(open.path, p.path);
  h.send({ type: 'document', path: p.path, version: 1, languageId: 'javascript', text: 'let a;', active: true, dirty: false });
  h.result(open);
  assert.deepEqual(await h.next('selection'), { type: 'selection', path: p.path,
    anchor: { line: 0, character: 1 }, activePosition: { line: 0, character: 3 } });
  await h.stop();
});

test('the window tells whether a test has an error to show', async t => {
  const { h, call, until } = await setup(t);
  call('vscode.runTestsById', Run, id('results', 'math'));
  const seen = await until(s => !s.running && s.historySize === 1);
  assert.equal(seen.run.running, false);
  assert.equal(await h.message(), null);
  for (const found of [true, false]) {
    call('vscode.peekTestError', id('results', 'math'));
    const asked = await h.next('peekTestError');
    assert.equal(asked.test, id('results', 'math'));
    h.result(asked, found);
    assert.equal(await h.message(), found);
  }
  await h.stop();
});

test('a list of profiles answers with what was chosen', async t => {
  const { h, call } = await setup(t);
  h.command('more');
  assert.equal(await h.message(), 'added');
  const rows = ({ items, options }) => items.map(({ handle, group, label, description, buttons }) =>
    [group, label, description, options.selectedRows.includes(handle), buttons?.map(button => button.tooltip)].map(value => value ?? null));
  const configure = ['Update Test Configuration'];
  const act = (list, action, more) => h.send({ type: 'quickInput', ...list.options.live, action, ...more });

  call('vscode.pickTestProfile', {});
  let list = await h.next('pick');
  assert.equal(list.placeholder, 'Pick a test profile to use');
  assert.equal(list.canPickMany, false);
  assert.deepEqual(rows(list), [
    ['Run', 'Run', 'Results', false, null], ['Debug', 'Debug', 'Results', false, null],
    ['Run', 'Zipped', 'More tests', false, configure], ['Run', 'Checked', 'More tests', false, null],
    ['Debug', 'Slowly', 'More tests', false, null]]);
  assert.ok(list.items.every(item => item.alwaysShow));
  act(list, 'selection', { value: [list.items[3].handle] });
  act(list, 'accept');
  const chosen = await h.message();
  assert.deepEqual([chosen.controllerId, chosen.label, chosen.group, chosen.isDefault, chosen.wasInitiallyDefault, chosen.supportsContinuousRun],
    ['more', 'Checked', Run, false, false, false]);
  assert.ok(Number.isInteger(chosen.profileId));

  call('vscode.pickMultipleTestProfiles', { placeholder: 'Which?', onlyGroup: Run, selected: [chosen], showConfigureButtons: false });
  list = await h.next('pick');
  assert.equal(list.placeholder, 'Which?');
  assert.equal(list.canPickMany, true);
  assert.deepEqual(rows(list), [[null, 'Run', 'Results', false, null], [null, 'Zipped', 'More tests', false, null],
    [null, 'Checked', 'More tests', true, null]]);
  act(list, 'selection', { value: [list.items[0].handle, list.items[1].handle] });
  act(list, 'accept');
  assert.deepEqual((await h.message()).map(profile => profile.label), ['Run', 'Zipped']);

  // Only what a test can use. Nobody chose anything here.
  call('vscode.pickTestProfile', { onlyForTest: { controllerId: 'more', item: { extId: id('more', 'all'), tags: [] } } });
  list = await h.next('pick');
  assert.deepEqual(rows(list), [['Run', 'Zipped', null, false, configure], ['Run', 'Checked', null, false, null]]);
  act(list, 'hide');
  assert.equal(await h.message(), null);

  // The gear of a row opens its configuration instead.
  call('vscode.pickMultipleTestProfiles', { onlyConfigurable: true });
  list = await h.next('pick');
  assert.deepEqual(rows(list), [['Run', 'Zipped', 'More tests', false, configure]]);
  act(list, 'button', { item: list.items[0].handle, handle: list.items[0].buttons[0].handle });
  assert.deepEqual([await h.message(), await h.message()].sort(), ['configured', null].sort());
  await h.stop();
});
