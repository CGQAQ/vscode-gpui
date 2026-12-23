import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

async function setup(t, { text = 'set a 5\nadd a 2\ntrap low battery\nprint a\n', ...options } = {}) {
  const p = project(t);
  const program = join(p.dir, 'demo.machine');
  writeFileSync(program, text);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/launch.json'), JSON.stringify({
    configurations: [{ name: 'Demo', type: 'machine', request: 'launch', program, stopOnEntry: true, ...options }],
  }));
  const h = await launch(t, p, resolve('test/machine-debug'));
  const action = (action, fields) => h.send({ type: 'debug', action, ...fields });
  const seen = [];
  const until = async (kind, matches = () => true) => {
    for (;;) {
      const { update } = await h.next('debug');
      seen.push(update);
      if (update.kind === kind && matches(update)) return update;
    }
  };
  const start = async () => {
    action('start');
    h.result(await h.next('pick'), 0);
    return until('stack');
  };
  const requests = async (...commands) => {
    h.command('machine.requests');
    return (await h.message()).filter(({ command }) => commands.includes(command)).map(({ command, ...args }) => args);
  };
  const stop = async () => { action('stopAll'); await until('state', u => u.status === 'idle'); };
  return { h, program, action, until, start, stop, requests, seen };
}

test('a breakpoint and an exception filter get the mode that the user picks', async t => {
  const { h, program, action, until, start, stop, requests, seen } = await setup(t);
  action('points', { added: [{ id: 'a', path: program, line: 2, enabled: true, mode: 'software' }] });
  await start();
  const { modes } = seen.find(update => update.kind === 'modes');
  assert.deepEqual(modes.map(mode => [mode.mode, mode.label, mode.appliesTo.length]),
    [['software', 'Software', 4], ['hardware', 'Hardware', 3]]);
  assert.deepEqual((await requests('setBreakpoints'))[0].breakpoints, [{ line: 2, mode: 'software' }]);
  action('mode', { id: 'a' });
  const pick = await h.next('pick');
  assert.equal(pick.placeholder, 'Select Breakpoint Mode');
  assert.deepEqual(pick.items.map(item => [item.label, item.description]),
    [['Software', 'As many as you like'], ['Hardware', 'Only four of them']]);
  h.result(pick, 1);
  await until('points', u => u.points[0].mode === 'hardware' && u.points[0].verified);
  assert.deepEqual((await requests('setBreakpoints')).at(-1).breakpoints, [{ line: 2, mode: 'hardware' }]);

  const { session, revision } = seen.findLast(update => update.kind === 'exceptions');
  action('exceptionMode', { session, revision, filter: 'trap' });
  h.result(await h.next('pick'), 1);
  const bound = await until('exceptions', u => u.filters[0].mode && u.filters[0].verified);
  assert.deepEqual(bound.settings, [{ debugType: 'machine', filter: 'trap', enabled: true, mode: 'hardware' }]);
  assert.deepEqual((await requests('setExceptionBreakpoints')).at(-1).filterOptions, [{ filterId: 'trap', mode: 'hardware' }]);
  await stop();
  await h.stop();
});

test('one command picks the exception filters that are on, also after the program', async t => {
  const { h, action, until, start, stop, requests, seen } = await setup(t);
  await start();
  action('toggleExceptionBreakpoints');
  const pick = await h.next('pick');
  assert.equal(pick.canPickMany, true);
  assert.equal(pick.placeholder, 'Pick enabled exception breakpoints');
  assert.deepEqual(pick.items.map(item => [item.label, item.picked]), [['Traps', true], ['Overflows', false]]);
  h.result(pick, [1]);
  await until('exceptions', u => u.filters[1].enabled && u.filters[1].verified && !u.filters[0].enabled);
  assert.deepEqual((await requests('setExceptionBreakpoints')).at(-1).filterOptions, [{ filterId: 'overflow' }]);
  await stop();
  const idle = await until('exceptions');
  assert.deepEqual(idle.filters.map(filter => [filter.enabled, filter.verified]), [[false, undefined], [true, undefined]]);
  action('exception', { session: idle.session, revision: idle.revision, filter: 'trap', field: 'enabled' });
  const changed = await until('exceptions');
  assert.deepEqual(changed.filters.map(filter => filter.enabled), [true, true]);
  await start();
  assert.deepEqual((await requests('setExceptionBreakpoints'))[0].filterOptions, [{ filterId: 'trap' }, { filterId: 'overflow' }]);
  assert.ok(seen.length);
  await stop();
  await h.stop();
});
