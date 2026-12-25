import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileUri, launch, project, testStates } from './helpers.mjs';

async function setup(t) {
  const p = project(t);
  p.math = join(p.root, 'math.test.js');
  p.texts = join(p.root, 'text.test.js');
  for (const path of [p.math, p.texts]) writeFileSync(path, 'line\n'.repeat(9));
  const h = await launch(t, p, 'test/test-results-fixture');
  const send = (op, id, args) => h.send({ type: 'testing', op, id, args });
  const until = testStates(h);
  const labels = s => s.items.map(i => i.label);
  send('open');
  const tree = await until(s => labels(s).includes('Math'));
  return { p, h, send, until, labels, id: name => tree.items.find(i => i.label === name).id };
}

test('a run tells its tasks, tests, messages and which output is whose', async t => {
  const { p, h, send, until } = await setup(t);
  send('run');
  const { run } = await until(s => !s.running && s.historySize === 1);
  const tests = new Map(run.tests.map(test => [test.label, test]));
  assert.match(run.name, /^Test run at /);
  assert.deepEqual(run.tasks, [{ name: 'Node tests', controller: 'results', running: false, coverage: false }]);
  assert.equal(run.running, false);
  assert.deepEqual([...tests].map(([label, { states }]) => [label, states[0]]).filter(([, state]) => state !== 'unset').sort(),
    [['adds numbers', 'passed'], ['divides numbers', 'failed'], ['joins lines', 'failed'], ['trims lines', 'skipped']]);
  assert.deepEqual([tests.get('adds numbers').run, tests.get('adds numbers').debug], [true, true]);

  const output = run.output.map(o => o.text).join('');
  assert.equal(output, '\x1b[1mStarting\x1b[0m 4 tests\r\n\x1b[32madded\x1b[0m 1 and 2\r\n');
  const [wrote] = tests.get('adds numbers').messages;
  assert.equal(output.slice(wrote.from, wrote.to), '\x1b[32madded\x1b[0m 1 and 2\r\n');
  // The lines that output is about. What a test wrote is with the test.
  assert.deepEqual([wrote.at.path, wrote.at.start.line], [p.math, 3]);
  assert.deepEqual(run.output.map(({ at }) => at?.start.line), [0, undefined]);

  const divides = tests.get('divides numbers');
  assert.deepEqual(divides.parents, ['Math']);
  assert.deepEqual([divides.at.path, divides.at.start.line], [p.math, 6]);
  const [wrong] = divides.messages;
  assert.equal(wrong.text, '\x1b[31mCannot divide\x1b[0m by zero');
  assert.deepEqual([wrong.location.start, wrong.location.end], [{ line: 7, character: 2 }, { line: 7, character: 13 }]);
  assert.deepEqual(wrong.stack.map(f => [f.label, f.at?.start.line, f.at?.start.character, f.at?.uri]), [
    ['divide', 1, 9, fileUri(p.math)], ['runner', 4, 2, fileUri(join(p.root, 'missing.js'))], ['native code', undefined, undefined, undefined]]);
  assert.deepEqual(wrong.stack.map(f => f.rough), [undefined, undefined, true]);

  const [lines, rich] = tests.get('joins lines').messages;
  assert.deepEqual([lines.text, lines.expected, lines.actual, lines.markdown], ['Lines differ', 'one\ntwo\nthree', 'one\n2\nthree', false]);
  assert.deepEqual([rich.markdown, rich.expected], [true, undefined]);
  await h.stop();
});

test('older runs are kept until they are cleared, and failed tests can be debugged again', async t => {
  const { h, send, until, id } = await setup(t);
  send('run', id('Text'));
  await until(s => !s.running && s.historySize === 1);
  h.command('results.fix');
  assert.equal((await h.next('message')).text, 'Fixed');
  h.command('testing.debugFailedFromLastRun');
  const { run } = await until(s => !s.running && s.historySize === 2);
  assert.deepEqual(run.tasks.map(task => task.name), ['Debugged tests']);
  assert.deepEqual(run.tests.filter(test => test.states[0] === 'passed').map(test => test.label), ['joins lines']);
  send('clear');
  assert.equal((await until(s => !s.historySize)).run, undefined);
  h.command('testing.reRunLastRun');
  assert.equal((await h.next('message')).text, 'No previous test run.');
  await h.stop();
});

test('the filter finds tests by name, tag, state and file', async t => {
  const { p, h, send, until, labels, id } = await setup(t);
  send('toggle', id('Math'));
  send('toggle', id('Text'));
  await until(s => s.items.length === 7);
  let expected;
  async function filter(text, names, options) {
    send('filter', undefined, [{ text, ...options }]);
    expected = ['Results', ...names];
    await until(s => labels(s).join() === expected.join());
  }
  const [math, text] = [['Math', 'adds numbers', 'divides numbers'], ['Text', 'joins lines', 'trims lines']];
  await filter('NUMBERS', math);
  await filter('numbers, !divides', math.slice(0, 2));
  await filter('!math', text);
  await filter('jnl', ['Text', 'joins lines'], { fuzzy: true });
  await filter('@results:slow', ['Math', 'divides numbers', 'Text', 'trims lines']);
  await filter('!@results:slow lines', ['Text', 'joins lines']);
  await filter('@doc', text, { file: fileUri(p.texts) });
  await filter('@openedFiles', [...math, ...text], { open: [fileUri(p.math), fileUri(p.texts)] });
  await filter('@doc divides', ['Math', 'divides numbers'], { file: fileUri(p.math) });
  // Running what is visible leaves out the rest.
  send('run', undefined, [{ visible: true }]);
  const { run } = await until(s => !s.running && s.historySize === 1);
  assert.deepEqual(run.tests.filter(test => test.states[0] !== 'unset').map(test => test.label), ['divides numbers']);
  await filter('@failed', ['Math', 'divides numbers']);
  send('filter', undefined, [{ text: '' }]);
  await until(s => s.items.length === 7);
  await h.stop();
});

test('extensions read the settings of the results, and values of the project change them', async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({
    'testing.automaticallyOpenPeekView': 'failureAnywhere', 'testing.resultsView.layout': 'treeLeft',
    'testing.defaultGutterClickAction': 'contextMenu', 'testing.countBadge': 'passed', 'testing.saveBeforeTest': false,
    'testing.followRunningTest': true,
  }));
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'reader', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { window, workspace } = require('vscode');
    exports.activate = () => {
      const settings = workspace.getConfiguration('testing');
      const names = ['automaticallyOpenTestResults', 'automaticallyOpenPeekView',
        'automaticallyOpenPeekViewDuringAutoRun', 'resultsView.layout', 'gutterEnabled', 'defaultGutterClickAction',
        'countBadge', 'saveBeforeTest', 'followRunningTest', 'alwaysRevealTestOnStateChange'];
      return window.showInformationMessage(JSON.stringify(names.map(name => [settings.inspect(name).defaultValue, settings.get(name)])));
    };`);
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), [
    ['openOnTestStart', 'openOnTestStart'], ['never', 'failureAnywhere'], [false, false], ['treeRight', 'treeLeft'],
    [true, true], ['run', 'contextMenu'], ['failed', 'passed'], [true, false], [false, true], [false, false]]);
  await h.stop();
});
