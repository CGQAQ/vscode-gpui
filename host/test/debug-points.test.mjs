import assert from 'node:assert/strict';
import { copyFileSync, mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { isHit } from '../src/debug/hits.mjs';
import { launch, project } from './helpers.mjs';

const extension = resolve('../examples/counter-debug');

async function setup(t) {
  const info = project(t);
  const path = join(info.root, 'demo.counter');
  mkdirSync(join(info.root, '.vscode'));
  copyFileSync(join(extension, '.vscode/launch.json'), join(info.root, '.vscode/launch.json'));
  copyFileSync(join(extension, 'demo.counter'), path);
  const h = await launch(t, info, extension);
  const updates = [];
  const action = (action, data = {}) => h.send({ type: 'debug', action, file: path, ...data });
  async function until(kind, matches = () => true) {
    for (;;) {
      const index = updates.findIndex(u => u.kind === kind && matches(u));
      if (index >= 0) return updates.splice(index, 1)[0];
      updates.push((await h.next('debug')).update);
    }
  }
  async function start() {
    action('start');
    h.result(await h.next('pick'), 0);
    await until('state', u => u.reason === 'entry');
  }
  return { h, path, action, until, start };
}

test('the languages with a debugger come after the start', async t => {
  const { h, until } = await setup(t);
  const { languages, debuggers } = await until('languages');
  assert.deepEqual([languages, debuggers], [['counter'], ['counter']]);
  await h.stop();
});

test('a debugger says something about breakpoints that it could not set', async t => {
  const { h, until, start } = await setup(t);
  await start();
  const { sessions } = await until('sessions', u => u.sessions.length);
  assert.deepEqual(sessions[0].unverified, {
    languages: ['counter'], text: "The program can't stop there. Look at the session.",
  });
  await h.stop();
});

test('a breakpoint waits until another one was hit', async t => {
  const { h, path, action, until, start } = await setup(t);
  const enabled = true;
  action('points', { added: [
    { id: 'last', path, line: 5, enabled, triggeredBy: 'first' },
    { id: 'first', path, line: 3, enabled },
    { id: 'early', path, line: 2, enabled, triggeredBy: 'first' },
  ] });
  const by = (update, id) => update.points.find(point => point.id === id);
  assert.equal(by(await until('points', u => u.points.length === 3), 'last').triggeredBy, 'first');
  await start();
  const waiting = await until('points', u => by(u, 'first').verified);
  assert.equal(by(waiting, 'last').pending, true);
  assert.equal(by(waiting, 'last').verified, undefined);
  action('continue');
  // Line 2 has a breakpoint too, but nothing was hit before it.
  await until('state', u => u.reason === 'breakpoint');
  assert.equal((await until('stack', u => u.frames[0].line > 1)).frames[0].line, 3);
  const armed = await until('points', u => by(u, 'last').verified);
  assert.equal(by(armed, 'last').pending, undefined);
  action('continue');
  await until('state', u => u.reason === 'breakpoint');
  assert.equal((await until('stack', u => u.frames[0].line > 3)).frames[0].line, 5);
  action('points', { removed: ['first'] });
  const left = await until('points', u => u.points.length === 2);
  assert.ok(left.points.every(point => !point.triggeredBy));
  action('stop');
  await until('state', u => u.status === 'idle');
  await h.stop();
});

test('breakpoints that are all off stop nothing, and a new one turns them on', async t => {
  const { h, path, action, until, start } = await setup(t);
  action('points', { added: [{ id: 'a', path, line: 3, enabled: true }] });
  action('activate', { value: false });
  assert.equal((await until('points', u => !u.activated)).points[0].enabled, true);
  await start();
  action('next');
  await until('stack', u => u.frames[0].line === 2);
  action('points', { added: [{ id: 'b', path, line: 5, enabled: true }], activated: true });
  await until('points', u => u.activated && u.points.length === 2 && u.points.every(point => point.verified));
  action('continue');
  assert.equal((await until('stack', u => u.frames[0].line > 2)).frames[0].line, 3);
  action('activate', { value: false });
  await until('points', u => !u.activated && u.points.length === 2 && u.points.every(point => point.verified === undefined));
  action('continue');
  await until('state', u => u.status === 'idle');
  await h.stop();
});

test('one change reaches files, functions and columns', async t => {
  const { h, path, action, until, start } = await setup(t);
  const enabled = true;
  action('restoreFunctions', { functions: [{ id: 'f', functionName: 'print', enabled }] });
  action('points', { added: [{ id: 'a', path, line: 2, enabled }, { id: 'b', path, line: 2, column: 5, enabled }] });
  const added = await until('points', u => u.points.length === 2);
  assert.deepEqual(added.points.map(point => point.column), [undefined, 5]);
  await start();
  await until('points', u => u.points.length === 2 && u.points.every(point => point.verified));
  action('points', { disable: ['a', 'f'], changed: [{ id: 'b', path, line: 2, column: 5, enabled, condition: 'count == 2' }] });
  const changed = await until('points', u => u.points[1]?.condition && u.points[1].verified);
  assert.equal(changed.functions[0].enabled, false);
  assert.equal(changed.points[0].enabled, false);
  action('continue');
  assert.equal((await until('stack', u => u.frames[0].line > 1)).frames[0].line, 2);
  action('points', { enable: ['f'], removed: ['a', 'b'] });
  const removed = await until('points', u => u.functions[0].verified && !u.points.length);
  assert.equal(removed.functions[0].enabled, true);
  action('points', { removed: ['f'] });
  await until('points', u => !u.functions.length);
  action('stop');
  await until('state', u => u.status === 'idle');
  await h.stop();
});

test('a running debugger names the places on a line', async t => {
  const { h, path, action, until, start } = await setup(t);
  action('locations', { lines: [2] });
  await start();
  action('locations', { path, lines: [2, 3] });
  assert.deepEqual((await until('locations', u => u.line === 2)).columns, [1, 5]);
  const print = await until('locations', u => u.line === 3);
  assert.deepEqual(print.columns, [1]);
  assert.equal(print.path, path);
  action('stop');
  await until('state', u => u.status === 'idle');
  await h.stop();
});

test('extensions see the settings and the changes of the window, and keep what a file move does not touch', async t => {
  const info = project(t);
  writeFileSync(join(info.dir, 'package.json'), JSON.stringify({
    name: 'watcher', publisher: 'local', version: '1.0.0', engines: { vscode: '*' }, main: 'main.cjs',
    activationEvents: ['*'],
  }));
  writeFileSync(join(info.dir, 'main.cjs'), `
const { debug, window, workspace } = require('vscode');
exports.activate = () => {
  debug.onDidChangeBreakpoints(({ added, removed, changed }) => {
    const show = all => all.map(bp => [bp.id, bp.location.range.start.line, bp.location.range.start.character, bp.enabled]);
    window.showInformationMessage(JSON.stringify([show(added), show(removed), show(changed)]));
  });
  const names = ['allowBreakpointsEverywhere', 'gutterMiddleClickAction', 'showBreakpointsInOverviewRuler', 'showInlineBreakpointCandidates',
    'showVariableTypes', 'autoExpandLazyVariables', 'focusWindowOnBreak', 'focusEditorOnBreak', 'openExplorerOnEnd',
    'closeReadonlyTabsOnEnd', 'breakpointsView.presentation', 'disassemblyView.showSourceCode', 'showSubSessionsInToolBar', 'hideLauncherWhileDebugging', 'terminal.clearBeforeReusing', 'onTaskErrors', 'hideSlowPreLaunchWarning', 'saveBeforeStart', 'confirmOnExit',
    ...['wordWrap', 'historySuggestions', 'collapseIdenticalLines', 'acceptSuggestionOnEnter', 'maximumLines'].map(name => 'console.' + name)];
  const config = workspace.getConfiguration('debug');
  window.showInformationMessage(JSON.stringify(names.map(name => config.inspect(name).defaultValue)));
};
`);
  const h = await launch(t, info, info.dir);
  const send = (action, data) => h.send({ type: 'debug', action, ...data });
  const { path } = info;
  assert.deepEqual(await h.message(), [false, 'logpoint', false, true, false, 'auto', true, true, false,
    false, 'list', true, false, false, false, 'prompt', false, 'allEditorsInActiveGroup', 'never', true, true, true, 'off', 10000]);
  const row = { id: 'a', path, line: 2, column: 4, enabled: true };
  send('points', { added: [row, { id: 'b', path, line: 1, enabled: true }] });
  assert.deepEqual(await h.message(), [[['a', 1, 3, true], ['b', 0, 0, true]], [], []]);
  send('points', { disable: ['a'] });
  assert.deepEqual(await h.message(), [[], [], [['a', 1, 3, false]]]);
  send('sync', { points: [{ ...row, enabled: false, path: path + '.moved' }, { id: 'c', path, line: 4, enabled: true }] });
  const [added, removed, changed] = await h.message();
  assert.deepEqual([added[0][0], removed, changed[0][0]], ['c', [['b', 0, 0, true]], 'a']);
  await h.stop();
});

test('a stop without names of breakpoints is compared by its place', () => {
  const frame = { path: '/a.js', line: 4, column: 3 };
  const hit = (bp, result, at = frame) => isHit({ path: '/a.js', line: 3, character: 0, ...bp }, result, undefined, at);
  assert.ok(hit({}));
  assert.ok(!hit({}, undefined, null));
  assert.ok(!hit({ path: '/b.js' }));
  assert.ok(!hit({ line: 4 }));
  assert.ok(hit({ line: 4 }, { line: 4 }));
  assert.ok(hit({ line: 4 }, undefined, { ...frame, endLine: 6 }));
  assert.ok(hit({ character: 2 }));
  assert.ok(!hit({ character: 7 }));
  assert.ok(hit({ character: 7 }, undefined, { ...frame, endColumn: 12 }));
  assert.ok(!isHit({ path: '/a.js', line: 3 }, { id: 2 }, [1], frame));
  assert.ok(isHit({ path: '/b.js', line: 9 }, { id: 1 }, [1], frame));
});
