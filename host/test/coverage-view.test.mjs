import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

async function measure(t) {
  const h = await launch(t, project(t), resolve('test/coverage-view-fixture'));
  h.command('testing.coverageAll');
  const { files } = await h.next('testCoverage');
  const file = name => files.find(file => basename(file.path) === name);
  const load = (name, request, options) => h.send({ type: 'testing', op: 'coverageDetails', id: file(name).id, request, ...options });
  return { h, files, file, load };
}

test('files report branches and functions, and details have the names of functions', async t => {
  const { h, file, load } = await measure(t);
  const { covered, total, branches, functions } = file('divide.js');
  assert.deepEqual([covered, total, branches, functions],
    [4, 6, { covered: 1, total: 2 }, { covered: 2, total: 3 }]);
  assert.equal(file('trim.js').branches, undefined);
  assert.equal(file('index.js').functions, undefined);
  load('divide.js', 1, { view: true });
  const { view, entries } = await h.next('testCoverageDetails');
  assert.equal(view, true);
  assert.deepEqual(entries.filter(e => e.declaration).map(e => [e.name, e.count]), [['divide', 3], ['round', 3], ['half', 0]]);
  const end = { line: 3, character: 3 };
  assert.deepEqual(entries.filter(e => e.arms.length).map(e => [e.missedBranches, e.arms]),
    [[1, [{ start: end, end, point: true, count: 0 }, { start: end, end, point: true, count: 3 }]]]);
  assert.ok(entries.every(e => e.declaration || e.name === undefined));
  await h.stop();
});

test('the view and the editor load details without disturbing each other', async t => {
  const { h, file, load } = await measure(t);
  load('divide.js', 1, { view: true });
  load('trim.js', 2, { view: true });
  load('divide.js', 3);
  load('words.js', 4, { view: true });
  const replies = [];
  while (replies.length < 4) replies.push(await h.next('testCoverageDetails'));
  const reply = request => replies.find(reply => reply.request === request);
  assert.deepEqual([1, 2, 3].map(request => [reply(request).id, reply(request).view, reply(request).entries.length]),
    [[file('divide.js').id, true, 9], [file('trim.js').id, true, 2], [file('divide.js').id, false, 9]]);
  assert.equal(reply(4).error, 'The extension could not load coverage for this file.');
  await h.stop();
});

test('several editors beside the active one load the details of their files', async t => {
  const { h, file, load } = await measure(t);
  load('divide.js', 1);
  load('trim.js', 2, { beside: true });
  load('divide.js', 3, { beside: true });
  load('divide.js', 4, { view: true });
  const replies = [];
  while (replies.length < 4) replies.push(await h.next('testCoverageDetails'));
  replies.sort((a, b) => a.request - b.request);
  assert.deepEqual(replies.map(reply => [reply.id, reply.view, reply.beside, reply.entries.length]),
    [[file('divide.js').id, false, false, 9], [file('trim.js').id, false, true, 2],
      [file('divide.js').id, false, true, 9], [file('divide.js').id, true, false, 9]]);
  await h.stop();
});

test('coverage can be closed and opened again until another run starts', async t => {
  const { h, files, load } = await measure(t);
  const send = op => h.send({ type: 'testing', op });
  send('closeCoverage');
  assert.deepEqual((await h.next('testCoverage')).files, []);
  load('divide.js', 1);
  send('openCoverage');
  assert.deepEqual((await h.next('testCoverage')).files, files);
  load('divide.js', 2);
  assert.equal((await h.next('testCoverageDetails')).request, 2);
  // The same tests again, with coverage or without it.
  h.command('testing.coverageLastRun');
  assert.deepEqual((await h.next('testCoverage')).files, []);
  assert.equal((await h.next('testCoverage')).files.length, 4);
  h.command('testing.runAll');
  assert.deepEqual((await h.next('testCoverage')).files, []);
  send('openCoverage');
  assert.equal((await h.next('message')).text, 'Run tests with coverage first.');
  h.command('testing.coverageLastRun');
  assert.equal((await h.next('testCoverage')).files.length, 4);
  await h.stop();
});

test('extensions read the settings of coverage, and values of the project change them', async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({
    'testing.displayedCoveragePercent': 'minimum', 'testing.coverageBarThresholds': { green: 80 },
  }));
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'reader', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { window, workspace } = require('vscode');
    exports.activate = () => {
      const settings = workspace.getConfiguration('testing');
      const names = ['showCoverageInExplorer', 'displayedCoveragePercent', 'coverageBarThresholds',
        'coverageToolbarEnabled', 'coverageMinimapEnabled'];
      return window.showInformationMessage(JSON.stringify(names.map(name => [settings.inspect(name).defaultValue, settings.get(name)])));
    };`);
  const h = await launch(t, p, p.dir);
  const usual = { red: 0, yellow: 60, green: 90 };
  assert.deepEqual(await h.message(), [
    [true, true], ['totalCoverage', 'minimum'], [usual, { ...usual, green: 80 }], [false, false], [true, true]]);
  await h.stop();
});
