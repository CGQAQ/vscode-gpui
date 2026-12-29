import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const raised = { filter: 'raised', label: 'Raised Exceptions', supportsCondition: true,
  description: 'Stop at the throw site', conditionDescription: 'Exception class' };
const uncaught = { filter: 'uncaught', label: 'Uncaught Exceptions', default: true };
const caps = { supportsExceptionFilterOptions: true, exceptionBreakpointFilters: [raised, uncaught] };

async function setup(t, first = {}, second = {}) {
  const p = project(t);
  const configurations = [first, second].map((options, index) => ({
    name: index ? 'Back' : 'Front', type: 'inline', request: 'launch', program: p.path,
    exceptionCaps: caps, ...options,
  }));
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/launch.json'), JSON.stringify({
    configurations, compounds: [{ name: 'Pair', configurations: ['Front', 'Back'] }],
  }));
  const h = await launch(t, p, resolve('test/inline-debug'));
  const action = (action, fields) => h.send({ type: 'debug', action, ...fields });
  const emit = (command, args) => h.send({ type: 'command', id: 'inline.loaded', args: [command, args] });
  const inspect = () => { h.command('inline.exceptions'); return h.message(); };
  const until = async (kind, matches = () => true) => {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === kind && matches(update)) return update;
    }
  };
  const start = async (index = 0) => {
    action('start', { browses: true });
    h.result(await h.next('pick'), index);
    let state;
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === 'exceptions') state = update;
      if (update.kind === 'sessions' && update.sessions.every(s => s.status === 'running')) {
        return { ...state, sessions: update.sessions };
      }
    }
  };
  const edit = ({ session, revision }, filter, value) => action('exception', {
    session, revision, filter, field: value == null ? 'enabled' : 'condition', value,
  });
  const stop = async () => { action('stopAll'); await until('state', u => u.status === 'idle'); };
  return { h, start, stop, action, emit, inspect, until, edit };
}

test('exception filters apply adapter defaults before configurationDone and support conditions and exception stops', async t => {
  const { h, start, edit, inspect, emit, until } = await setup(t);
  const initial = await start();
  assert.deepEqual(initial.filters.map(f => [f.enabled, f.supportsCondition, f.verified]),
    [[false, true, undefined], [true, false, true]]);
  assert.equal(initial.filters[0].conditionDescription, 'Exception class');
  assert.equal(initial.filters[0].description, raised.description);
  assert.deepEqual(initial.settings, []);
  assert.deepEqual(await inspect(), { configured: true,
    requests: [{ filters: [], filterOptions: [{ filterId: 'uncaught' }], configured: false }] });
  edit(initial, 'uncaught', 'unsupported');
  edit(initial, 'raised');
  await until('exceptions', u => u.filters[0].verified);
  edit(initial, 'raised', ' TypeError ');
  const bound = await until('exceptions', u => u.filters[0].verified && u.filters[0].condition);
  assert.equal(bound.filters[0].condition, 'TypeError');
  const { requests } = await inspect();
  assert.equal(requests.length, 3);
  assert.deepEqual(requests[2], { configured: true, filters: [], filterOptions: [
    { filterId: 'raised', condition: 'TypeError' }, { filterId: 'uncaught' },
  ] });
  emit('raiseException', { name: 'TypeError' });
  await until('state', u => u.status === 'paused' && u.reason === 'exception');
  await until('stack');
  edit(initial, 'raised', ' ');
  await until('exceptions', u => u.filters[0].verified && !u.filters[0].condition);
  assert.deepEqual((await inspect()).requests.at(-1).filterOptions[0], { filterId: 'raised' });
  await h.stop();
});

test('classic adapters use filter IDs, accept optional verification, and receive an empty list on disable', async t => {
  const { h, start, inspect, edit, until } = await setup(t, {
    exceptionCaps: { exceptionBreakpointFilters: [raised, uncaught, {}, uncaught] }, noVerification: true,
  });
  const state = await start();
  assert.equal(state.filters.length, 2);
  assert.equal(state.filters[0].supportsCondition, false);
  assert.equal(state.filters[1].verified, undefined);
  edit(state, 'raised', 'unsupported');
  edit(state, 'uncaught');
  await until('exceptions', u => !u.filters[1].enabled);
  assert.deepEqual((await inspect()).requests, [
    { filters: ['uncaught'], configured: false }, { filters: [], configured: true },
  ]);
  await h.stop();
});

test('only legacy initialization requires an empty exception request when no filters are advertised', async t => {
  const { h, start, stop, inspect } = await setup(t, { exceptionCaps: {} },
    { exceptionCaps: { supportsConfigurationDoneRequest: false } });
  await start();
  assert.deepEqual((await inspect()).requests, []);
  await stop();
  await start(1);
  assert.deepEqual((await inspect()).requests, [{ configured: false, filters: [] }]);
  await h.stop();
});

test('restore scopes choices by debugger type, ignores stale edits and preserves settings across relaunch', async t => {
  const { h, start, stop, action, edit, until, inspect } = await setup(t);
  const saved = { debugType: 'inline', filter: 'raised', enabled: true, condition: 'RangeError' };
  const unrelated = { debugType: 'other', filter: 'raised', enabled: false };
  action('restoreExceptions', { settings: [saved, unrelated, null, { ...saved, enabled: 1 }] });
  const state = await start();
  assert.deepEqual(state.settings, [saved, unrelated]);
  assert.equal(state.filters[0].condition, 'RangeError');
  edit(state, 'uncaught');
  await until('exceptions', u => !u.filters[1].enabled);
  await stop();
  const restarted = await start(1);
  assert.notEqual(restarted.session, state.session);
  assert.equal(restarted.filters[1].enabled, false);
  edit(state, 'raised');
  action('restoreExceptions', { settings: [{ ...saved, enabled: false }] });
  assert.deepEqual((await inspect()).requests, [{ configured: false, filters: [],
    filterOptions: [{ filterId: 'raised', condition: 'RangeError' }] }]);
  await h.stop();
});

test('changing capabilities never broadens a saved condition and invalidates old picker edits', async t => {
  const { h, start, action, inspect, emit, edit, until } = await setup(t);
  action('restoreExceptions', { settings: [{ debugType: 'inline', filter: 'raised', enabled: true, condition: 'Error' }] });
  const initial = await start();
  emit('exceptionCaps', { supportsExceptionFilterOptions: false });
  const changed = await until('exceptions', u => u.filters[1].verified && !u.filters[0].supportsCondition);
  assert.equal(changed.filters[0].verified, false);
  assert.match(changed.filters[0].message, /unsupported/);
  edit(initial, 'raised', '');
  assert.deepEqual((await inspect()).requests.at(-1), { filters: ['uncaught'], configured: true });
  edit(changed, 'raised', '');
  await until('exceptions', u => u.filters[0].verified);
  assert.deepEqual((await inspect()).requests.at(-1).filters, ['raised', 'uncaught']);
  emit('exceptionCaps', { exceptionBreakpointFilters: [] });
  await until('exceptions', u => u.filters.length === 0);
  emit('exceptionCaps', { exceptionBreakpointFilters: [raised] });
  await until('exceptions', u => u.filters[0]?.verified);
  assert.deepEqual((await inspect()).requests.at(-1).filters, ['raised']);
  await h.stop();
});

test('binding events and rejected conditions are isolated, and delayed verification cannot replace newer edits', async t => {
  const { h, start, action, emit, edit, until } = await setup(t);
  action('restoreExceptions', { settings: [{ debugType: 'inline', filter: 'raised', enabled: true }] });
  const state = await start();
  emit('exceptionEvent', { reason: 'changed', breakpoint: { id: 51, verified: false, message: 'unbound' } });
  const changed = await until('exceptions', u => u.filters[1].message === 'unbound');
  assert.equal(changed.filters[0].verified, true);
  edit(state, 'raised', 'bad');
  const bad = await until('exceptions', u => u.filters[0].message === 'Invalid exception condition');
  assert.equal(bad.filters[1].verified, true);
  edit(state, 'raised', 'reject');
  await until('exceptions', u => u.filters.every(f => f.message === 'Invalid exception configuration'));
  edit(state, 'raised', 'pending');
  await until('output', u => u.text === 'Waiting for filters');
  edit(state, 'raised', 'current');
  await until('exceptions', u => u.filters[0].verified && u.filters[0].condition === 'current');
  emit('exceptionEvent', { reason: 'removed', breakpoint: { id: 51, verified: false } });
  const removed = await until('exceptions', u => /Removed/.test(u.filters[1].message));
  assert.equal(removed.filters[0].verified, true);
  await h.stop();
});

test('compound peers share explicit choices but keep their own filter lists, defaults and verification', async t => {
  const { h, start, action, edit, until, inspect } = await setup(t, { rejectExceptions: true },
    { exceptionCaps: { exceptionBreakpointFilters: [{ ...raised, default: true }] } });
  const state = await start(2);
  const [front, back] = state.sessions;
  assert.equal(state.filters[1].verified, false);
  action('focus', { id: back.id });
  const other = await until('exceptions', u => u.session === back.id);
  assert.equal(other.filters.length, 1);
  assert.equal(other.filters[0].verified, true);
  edit(state, 'uncaught');
  edit(other, 'raised');
  await until('exceptions', u => !u.filters[0].enabled);
  assert.deepEqual((await inspect()).requests.at(-1).filters, []);
  action('focus', { id: front.id });
  const returned = await until('exceptions', u => u.session === front.id);
  assert.equal(returned.filters[0].enabled, false);
  assert.equal(returned.filters[1].enabled, true);
  assert.deepEqual((await inspect()).requests.at(-1).filterOptions, [{ filterId: 'uncaught' }]);
  await h.stop();
});

test('duplicate capabilities do not rebind, and run-without-debugging never installs filters', async t => {
  const { h, start, emit, stop, inspect } = await setup(t, {}, { noDebug: true });
  await start();
  emit('exceptionCaps', caps);
  assert.equal((await inspect()).requests.length, 1);
  await stop();
  const run = await start(1);
  assert.deepEqual(run.filters, []);
  assert.deepEqual((await inspect()).requests, []);
  await h.stop();
});

test('stopping with a pending edit retires its verification before immediate restart', async t => {
  const { h, start, stop, edit, until, inspect } = await setup(t, {}, { exceptionCaps: { exceptionBreakpointFilters: [uncaught] } });
  const initial = await start();
  edit(initial, 'raised');
  await until('exceptions', u => u.filters[0].verified);
  edit(initial, 'raised', 'pending');
  await until('output', u => u.text === 'Waiting for filters');
  await stop();
  const next = await start(1);
  assert.notEqual(next.session, initial.session);
  assert.deepEqual(next.filters.map(f => f.filter), ['uncaught']);
  assert.equal(next.filters[0].verified, true);
  assert.equal(next.settings[0].condition, 'pending');
  assert.deepEqual((await inspect()).requests, [{ filters: ['uncaught'], configured: false }]);
  await h.stop();
});
