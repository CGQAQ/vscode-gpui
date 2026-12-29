import assert from 'node:assert/strict';
import { test } from 'node:test';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { join, resolve } from 'node:path';
import { merged } from '../src/debug/hits.mjs';
import { launch, project } from './helpers.mjs';

const FIXTURE = resolve('test/debug-session');
const process_ = (label, code, extra) => ({ type: 'process', label, command: process.execPath, args: ['-e', code], ...extra });

async function fixture(t, configurations = [], { tasks, compounds, settings } = {}) {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  const file = join(p.root, '.vscode/launch.json');
  const write = rows => writeFileSync(file, JSON.stringify({ configurations: rows, compounds }));
  const rows = configurations.map(row => ({ type: 'session', request: 'launch', program: p.path, ...row }));
  if (rows.length) write(rows);
  if (tasks) writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({ tasks }));
  if (settings) writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  const h = await launch(t, p, FIXTURE);
  const send = (action, data) => h.send({ type: 'debug', action, ...data });
  async function update(kind, match = () => true) {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === kind && match(update)) return update;
    }
  }
  return {
    p, h, file, rows, write, send, update,
    state: status => update('state', state => state.status === status),
    async start(index = 0) {
      send('start', { browses: true });
      h.result(await h.next('pick'), index);
    },
    async seen() {
      h.command('session.seen');
      const { seen, live } = await h.message();
      return { live, seen: seen.filter(([name]) => !name.endsWith('setBreakpoints')) };
    },
  };
}

test('a debugger without a restart of its own ends the program and starts it again', async t => {
  const f = await fixture(t, [{ name: 'App', value: 1 }]);
  f.send('restart');
  const { selected } = await f.update('sessions', ({ sessions }) => sessions[0]?.status === 'running');
  f.send('restart', { sessionId: selected });
  // The window goes on showing the session, and a stale command does nothing.
  const between = await f.update('sessions', ({ sessions }) => sessions[0]?.status === 'starting');
  assert.deepEqual([between.selected, between.sessions.length], [selected, 1]);
  f.send('pause', { sessionId: selected });
  const { from, to } = await f.update('restarted');
  assert.equal(from, selected);
  assert.notEqual(to, selected);
  const after = await f.update('sessions', ({ sessions }) => sessions[0]?.status === 'running');
  assert.deepEqual([after.selected, after.sessions.map(s => [s.id, s.name])], [to, [[to, 'App']]]);
  assert.deepEqual(await f.seen(), { live: 1, seen: [
    ['App launch', { value: 1 }], ['App disconnect', { restart: true, terminateDebuggee: true }], ['App launch', { value: 1 }],
  ] });
  f.send('stop', { sessionId: to });
  await f.state('idle');
  assert.deepEqual((await f.seen()).seen, [['App disconnect', { terminateDebuggee: true }]]);
  await f.h.stop();
});

const asks = { supportsTerminateRequest: true };

test('Stop asks the program to end, and once more ends it', async t => {
  const f = await fixture(t, [{ name: 'App', can: asks, takes: 100 }, { name: 'Busy', can: asks, stays: true }, { name: 'Sure', can: asks, refuses: true },
    { name: 'Far', can: asks, request: 'attach' }]);
  const run = async (name, ...actions) => {
    f.send('start', { browses: true });
    await f.h.take(name);
    await f.state('running');
    await f.seen();
    for (const action of actions) {
      f.send(action);
      if (action !== actions.at(-1)) await f.update('output', ({ text }) => text.includes('cleans up'));
    }
  };
  await run('App', 'stop');
  await f.update('output', ({ text }) => text.includes('App cleans up'));
  await f.state('idle');
  assert.deepEqual((await f.seen()).seen, [['App terminate', { restart: false }], ['App disconnect', { terminateDebuggee: false }]]);
  await run('Busy', 'stop', 'stop');
  await f.state('idle');
  assert.deepEqual((await f.seen()).seen, [['Busy terminate', { restart: false }], ['Busy disconnect', { terminateDebuggee: true }]]);
  // One that goes on without the debugger is not asked, and neither is one that somebody else has started.
  await run('Far', 'stop');
  await f.state('idle');
  assert.deepEqual((await f.seen()).seen, [['Far disconnect', { terminateDebuggee: false }]]);
  // It says why, and stays.
  await run('Sure', 'stop');
  assert.equal((await f.h.next('error')).text, 'Not now');
  f.send('stop');
  await f.state('idle');
  assert.deepEqual((await f.seen()).seen, [['Sure terminate', { restart: false }], ['Sure disconnect', { terminateDebuggee: true }]]);
  await f.h.stop(/Error: Not now/);
});

test('a program cleans up before it starts again, but not for long', async t => {
  const f = await fixture(t, [{ name: 'App', can: asks }, { name: 'Busy', can: asks, stays: true }]);
  for (const name of ['App', 'Busy']) {
    f.send('start', { browses: true });
    await f.h.take(name);
    await f.state('running');
    await f.seen();
    f.send('restart');
    await f.update('restarted');
    await f.state('running');
    const { live, seen } = await f.seen();
    const leaves = name === 'App' ? { terminateDebuggee: false } : { restart: true, terminateDebuggee: false };
    assert.deepEqual([live, seen], [1, [[name + ' terminate', { restart: true }], [name + ' disconnect', leaves], [name + ' launch', {}]]]);
    f.send('stop');
    if (name === 'Busy') f.send('stop');
    await f.state('idle');
  }
  await f.h.stop();
});

test('with stopAll, all programs of a compound clean up, and then each one ends alone', async t => {
  const rows = ['Front', 'Back'].map(name => ({ name, can: asks, stays: true }));
  const f = await fixture(t, rows, { compounds: [{ name: 'Both', configurations: ['Front', 'Back'], stopAll: true }] });
  await f.start(2);
  await f.update('sessions', ({ sessions }) => sessions.length === 2 && sessions.every(s => s.status === 'running'));
  await f.seen();
  const cleaning = new Set();
  f.send('stop');
  while (cleaning.size < 2) cleaning.add((await f.update('output', ({ text }) => text.includes('cleans up'))).text);
  assert.deepEqual((await f.seen()).seen.map(([name]) => name).sort(), ['Back terminate', 'Front terminate']);
  f.send('stop');
  await f.update('sessions', ({ sessions }) => sessions.length === 1);
  assert.equal((await f.seen()).seen.length, 1);
  f.send('stop');
  await f.state('idle');
  await f.h.stop();
});

test('a program can stop in the cell of a notebook, which has an address', async t => {
  const cell = 'vscode-notebook-cell:/c%3A/my%20plan.ipynb#W2sZmlsZQ%3D%3D';
  const frame = path => ({ id: 1, name: 'cell', line: 2, column: 1, source: { name: 'made up', path } });
  const f = await fixture(t, [{ name: 'App', stops: true, frames: [frame(cell)], can: { supportsBreakpointLocationsRequest: true } }]);
  f.send('points', { added: [{ id: 'one', path: cell, line: 2, enabled: true }] });
  const { points } = await f.update('points', ({ points }) => points.length);
  assert.deepEqual([points[0].path, points[0].line], [cell, 2]);
  await f.start();
  const { frames } = await f.update('stack');
  assert.deepEqual([frames[0].path, frames[0].line], [cell, 2]);
  f.send('locations', { path: cell, lines: [2] });
  const places = await f.update('locations');
  assert.deepEqual([places.path, places.columns], [cell, [3]]);
  f.h.command('session.seen');
  const { seen } = await f.h.message();
  assert.deepEqual(seen.find(([name]) => name.endsWith('setBreakpoints')), ['App setBreakpoints', { lines: [2], cell }]);
  f.send('stop');
  await f.state('idle');
  await f.h.stop();
});

test('a question about places waits for a debugger that is not ready', async t => {
  const f = await fixture(t, [{ name: 'App', late: 300, can: { supportsBreakpointLocationsRequest: true } }]);
  await f.start();
  await f.state('running');
  f.send('locations', { path: f.p.path, lines: [1] });
  assert.deepEqual((await f.update('locations')).columns, [3]);
  f.send('stop');
  await f.state('idle');
  await f.h.stop();
});

test('a restart takes a changed launch.json', async t => {
  const f = await fixture(t, [{ name: 'App', value: 1, can: { supportsRestartRequest: true } }]);
  await f.start();
  await f.state('running');
  f.send('restart');
  await f.state('paused');
  assert.deepEqual((await f.seen()).seen.at(-1), ['App restart', { value: 1 }]);
  f.write([{ ...f.rows[0], value: 2 }]);
  f.send('restart');
  await f.state('paused');
  assert.deepEqual((await f.seen()).seen, [['App restart', { value: 2 }]]);
  await f.h.stop();
});

test('a long list comes in parts, and a very long one in parts of parts', async t => {
  const f = await fixture(t, [{ name: 'App', stops: true, can: { supportsSetVariable: true }, scopes: { Locals: { variablesReference: 1 } }, lists: {
    1: { names: ['many', 'most', 'few', 'broken', 'plain'], of: {
      many: { variablesReference: 2, namedVariables: 1, indexedVariables: 250 }, most: { variablesReference: 3, indexedVariables: 1_000_001 },
      few: { variablesReference: 4, indexedVariables: 100 }, broken: { variablesReference: 5 }, plain: { variablesReference: 6 },
    } },
    2: { names: ['length'] }, 3: {}, 4: {}, 5: 'Out of reach', 6: { count: 10_200 },
  } }]);
  await f.start();
  const { context } = await f.update('stack');
  const inside = async parent => {
    if (parent > 1) f.send('variables', { id: parent });
    const { items } = await f.update('variables', update => update.parent === parent);
    return items;
  };
  const names = items => items.map(item => item.name);
  let [many, most, few, broken, plain] = await inside(1);
  await f.seen();
  const parts = await inside(many.reference);
  assert.deepEqual(names(parts), ['length', '[0..99]', '[100..199]', '[200..249]']);
  assert.ok(parts[1].reference > 2 ** 31 && !parts[1].editable && parts[0].editable);
  const last = await inside(parts[3].reference);
  assert.deepEqual([last.length, last[0].name, last.at(-1).value], [50, '200', '249']);
  assert.deepEqual((await f.seen()).seen, [
    ['variables 2', { filter: 'named' }], ['variables 2', { filter: 'indexed', start: 200, count: 50 }],
  ]);
  // The debugger knows nothing about our parts.
  f.send('setValue', { parent: parts[3].reference, name: '201', value: '7', context });
  await f.update('stack');
  // That reads everything again.
  [many, most, few, broken, plain] = await inside(1);
  assert.deepEqual((await f.seen()).seen.find(([name]) => name === 'set'), ['set', { variablesReference: 2, name: '201', value: '7' }]);
  const big = await inside(most.reference);
  assert.deepEqual([big.length, big[0].name, big.at(-1).name], [2, '[0..999999]', '[1000000..1000000]']);
  const [first] = await inside(big[0].reference);
  assert.equal(first.name, '[0..9999]');
  assert.deepEqual(names(await inside(first.reference)).slice(98), ['[9800..9899]', '[9900..9999]']);
  assert.equal((await inside(few.reference)).length, 100);
  assert.deepEqual((await inside(broken.reference)).map(item => [item.name, item.value, item.failed]), [['', 'Out of reach', true]]);
  // This one never said how long it is.
  const all = await inside(plain.reference);
  assert.deepEqual([all.length, all.at(-1).value], [10_001, 'There are 200 more values.']);
  await f.h.stop();
});

test('values that are others than at the last stop are marked', async t => {
  const box = (width, depth) => ({ 1: { names: ['box', 'same', 'same', 'late'], of: {
    box: { value: 'Box', variablesReference: 2 + depth }, late: { value: String(width), presentationHint: { visibility: 'internal' } },
  } }, [2 + depth]: { names: ['width', 'name'], of: { width: { value: width + '\x1b[0m' }, name: { value: 'long '.repeat(40) + width } } } });
  const f = await fixture(t, [{ name: 'App', stops: true, can: { supportsANSIStyling: true }, scopes: { Locals: { variablesReference: 1 } }, lists: box(1, 0),
    inside: { it: { result: 'one' } } }]);
  await f.start();
  let { context } = await f.update('stack');
  const inside = async parent => (await f.update('variables', update => update.parent === parent)).items;
  const marks = items => items.map(item => !!item.changed);
  const watch = async () => {
    f.send('watch', { expression: 'it', context });
    return (await f.update('watch')).item;
  };
  const open = async parent => {
    f.send('variables', { id: parent });
    return inside(parent);
  };
  // Nothing is new at the first stop.
  let locals = await inside(1);
  assert.deepEqual(marks(locals), [false, false, false, false]);
  assert.deepEqual(locals.map(item => [item.styled, item.quiet]), [[], [], [], [null, true]].map(([a, b]) => [a ?? undefined, b]));
  const first = await open(2);
  assert.deepEqual([marks(first), first[0].styled], [[false, false], true]);
  assert.equal((await watch()).changed, undefined);
  const step = async values => {
    f.h.send({ type: 'command', id: 'session.become', args: [values] });
    ({ context } = await f.update('stack'));
    return inside(1);
  };
  // The numbers of values are others, and the names are not.
  assert.deepEqual(marks(await step({ lists: box(2, 5), inside: { it: { result: 'two' } } })), [false, false, false, true]);
  assert.deepEqual(marks(await open(7)), [true, true]);
  assert.equal((await watch()).changed, true);
  // Only what has changed since.
  assert.equal((await watch()).changed, undefined);
  assert.deepEqual(marks(await step({ lists: box(2, 0) })), [false, false, false, false]);
  assert.deepEqual(marks(await open(2)), [false, false]);
  await f.h.stop();
});

test('a value leads to its place in the program', async t => {
  const f = await fixture(t, [{ name: 'App', stops: true, scopes: { Locals: { variablesReference: 1 } },
    lists: { 1: { names: ['run', 'plain'], of: { run: { valueLocationReference: 8 }, plain: { valueLocationReference: 0 } } } },
    inside: { run: { valueLocationReference: 9 } }, places: { 9: { source: { name: 'made.js', sourceReference: 3 }, line: 4 }, 10: {} } }]);
  f.rows[0].places[8] = { source: { path: f.p.path }, line: 2, column: 5 };
  f.write(f.rows);
  await f.start();
  await f.update('stack');
  const { session, context } = await f.update('console', update => update.context);
  const { items } = await f.update('variables', update => update.parent === 1);
  assert.deepEqual(items.map(item => item.location), [8, undefined]);
  f.send('locate', { id: 8 });
  const { place } = await f.update('place');
  assert.deepEqual([place.path, place.line, place.column], [f.p.path, 2, 5]);
  f.send('repl', { expression: 'run', context });
  const { location } = await f.update('output', update => update.value);
  assert.equal(location, 9);
  // This one is in a text that only the debugger has.
  f.send('locate', { id: 9, session });
  const { place: made } = await f.update('place');
  assert.deepEqual([made.name, made.line, made.column, !!made.uri, made.path], ['made.js', 4, 1, true, undefined]);
  f.send('locate', { id: 10 });
  assert.equal((await f.h.next('message')).text, 'The debugger does not know this place.');
  f.send('locate', { id: 9, session: 'gone' });
  assert.match((await f.h.next('message')).text, /^No debugger available/);
  await f.h.stop();
});

test('the long work of a debugger has a bar, then a message, and can be cancelled', async t => {
  const f = await fixture(t, [{ name: 'App', can: { supportsCancelRequest: true } }]);
  await f.start();
  await f.state('running');
  await f.seen();
  const say = (event, body) => f.h.send({ type: 'command', id: 'session.say', args: [event, body] });
  const next = async () => {
    const { id, title, message, percent, cancellable, done, place, view } = await f.h.next('progress');
    return { id, shown: [place, view ?? title, message, percent, cancellable, done] };
  };
  // Short work gets no message.
  say('progressStart', { progressId: 'short', title: 'Reading' });
  const bar = await next();
  assert.deepEqual(bar.shown, ['view', 'workbench.view.debug', '', undefined, false, false]);
  say('progressEnd', { progressId: 'short' });
  assert.deepEqual((await next()).shown.at(-1), true);
  // What came before the message is in it.
  say('progressStart', { progressId: 'long', title: 'Reading symbols', message: 'one', cancellable: true });
  say('progressUpdate', { progressId: 'long', message: 'two', percentage: 40 });
  const [long, note, told] = [await next(), await next(), await next()];
  assert.deepEqual(note.shown, ['notification', 'Session Test: Reading symbols', '', undefined, true, false]);
  assert.deepEqual(told.shown.slice(2, 4), ['two', 40]);
  say('progressUpdate', { progressId: 'long', percentage: 55 });
  assert.deepEqual((await next()).shown.slice(2, 4), ['two', 55]);
  // An update of other work says nothing about this one.
  say('progressUpdate', { progressId: 'gone', percentage: 99 });
  f.h.send({ type: 'cancelProgress', id: note.id });
  const closed = await next();
  assert.deepEqual([closed.id, closed.shown.at(-1)], [note.id, true]);
  assert.deepEqual((await f.seen()).seen.filter(([name]) => name === 'cancel'), [['cancel', { progressId: 'long' }]]);
  say('progressUpdate', { progressId: 'long', percentage: 60 });
  say('progressEnd', { progressId: 'long' });
  const ended = await next();
  assert.deepEqual([ended.id, ended.shown.at(-1)], [long.id, true]);
  // Nothing goes on after the end of the program.
  say('progressStart', { progressId: 'last', title: 'Reading' });
  const last = await next();
  f.send('stop');
  const end = await next();
  assert.deepEqual([end.id, end.shown.at(-1)], [last.id, true]);
  await f.state('idle');
  await f.h.stop();
});

test('a debugger can ask for a new session, with its data and without tasks', async t => {
  const task = label => process_(label, '');
  const own = { preLaunchTask: 'Build', postDebugTask: 'Clean', preRestartTask: 'First', postRestartTask: 'Last' };
  const f = await fixture(t, [{ name: 'App', value: 1, ...own }, { name: 'Own', can: { supportsRestartRequest: true }, ...own }],
    { tasks: ['Build', 'Clean', 'First', 'Last'].map(task) });
  const phases = async (...wanted) => {
    for (const phase of wanted) {
      const review = await f.h.next('taskConfirm');
      assert.equal(review.source.split(' · ')[0], phase);
      f.h.result(review, true);
    }
  };
  const all = ['preRestartTask', 'postDebugTask', 'preLaunchTask', 'postRestartTask'];
  await f.start();
  await phases('preLaunchTask');
  await f.state('running');
  await f.seen();
  f.h.send({ type: 'command', id: 'session.end', args: [{ restart: { port: 7 } }] });
  await f.update('restarted');
  await f.state('running');
  assert.deepEqual((await f.seen()).seen, [
    ['App disconnect', { restart: true, terminateDebuggee: false }], ['App launch', { value: 1, data: { port: 7 } }],
  ]);
  // The next one is like the first, and has all tasks.
  f.send('restart');
  await phases(...all);
  await f.state('running');
  assert.deepEqual((await f.seen()).seen.at(-1), ['App launch', { value: 1 }]);
  f.h.send({ type: 'command', id: 'session.end', args: [{}] });
  await phases('postDebugTask');
  await f.state('idle');
  // This one starts again by itself.
  f.send('start', { browses: true });
  await f.h.take('Own');
  await phases('preLaunchTask');
  await f.state('running');
  await f.seen();
  f.h.send({ type: 'command', id: 'session.end', args: [{ restart: true }] });
  await f.state('paused');
  assert.deepEqual((await f.seen()).seen, [['Own restart', { data: true }]]);
  f.send('restart');
  await phases(...all);
  await f.state('paused');
  assert.deepEqual((await f.seen()).seen, [['Own restart', {}]]);
  await f.h.stop();
});

test('an adapter that somebody has started alone waits at a port', async t => {
  const heard = [];
  const server = createServer(socket => {
    let text = '';
    socket.setEncoding('utf8').on('error', () => {}).on('data', data => {
      text += data;
      for (let found; found = /^Content-Length: (\d+)\r\n\r\n/.exec(text);) {
        const end = found[0].length + Number(found[1]);
        if (text.length < end) return;
        const { seq, command } = JSON.parse(text.slice(found[0].length, end));
        text = text.slice(end);
        heard.push(command);
        const say = message => {
          const body = JSON.stringify(message);
          socket.write('Content-Length: ' + body.length + '\r\n\r\n' + body);
        };
        say({ seq: heard.length, type: 'response', request_seq: seq, command, success: true, body: command === 'threads' ? { threads: [] } : {} });
        if (command === 'launch') say({ seq: 100, type: 'event', event: 'initialized' });
      }
    });
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  t.after(() => server.close());
  const f = await fixture(t, [{ name: 'App', debugServer: server.address().port }]);
  await f.start();
  await f.state('running');
  assert.deepEqual(heard.slice(0, 2), ['initialize', 'launch']);
  assert.deepEqual((await f.seen()).live, 0);
  f.send('stop');
  await f.state('idle');
  assert.equal(heard.at(-1), 'disconnect');
  await f.h.stop();
});

test('Stop ends a restart whose program is gone already', async t => {
  const f = await fixture(t, [{ name: 'App', preLaunchTask: 'Build', postDebugTask: 'Clean' }],
    { tasks: [process_('Build', ''), process_('Clean', '')] });
  await f.start();
  f.h.result(await f.h.next('taskConfirm'), true);
  const { selected } = await f.update('sessions', ({ sessions }) => sessions[0]?.status === 'running');
  f.send('restart');
  const clean = await f.h.next('taskConfirm');
  assert.match(clean.source, /^postDebugTask/);
  f.h.result(clean, true);
  const build = await f.h.next('taskConfirm');
  assert.match(build.source, /^preLaunchTask/);
  f.send('stop', { sessionId: selected });
  await f.state('idle');
  assert.deepEqual(await f.seen(), { live: 0, seen: [
    ['App launch', {}], ['App disconnect', { restart: true, terminateDebuggee: true }],
  ] });
  await f.h.stop();
});

test('one member of a group restarts alone', async t => {
  const f = await fixture(t, [{ name: 'Front' }, { name: 'Back' }],
    { compounds: [{ name: 'Both', configurations: ['Front', 'Back'], stopAll: true }] });
  await f.start(2);
  const both = await f.update('sessions', ({ sessions }) => sessions.length === 2 && sessions.every(s => s.status === 'running'));
  const group = both.sessions[0].group;
  f.send('restart');
  const after = await f.update('sessions', ({ sessions }) =>
    sessions.every(s => s.status === 'running') && !sessions.some(s => s.id === both.selected));
  assert.deepEqual(after.sessions.map(s => [s.name, s.group]), [['Back', group], ['Front', group]]);
  assert.equal(after.sessions.find(s => s.id === after.selected).name, 'Front');
  f.send('stop');
  await f.state('idle');
  assert.equal((await f.seen()).live, 0);
  await f.h.stop();
});

test('a member that cannot start again leaves the others alone', async t => {
  const f = await fixture(t, [{ name: 'Front', fails: 2 }, { name: 'Back' }],
    { compounds: [{ name: 'Both', configurations: ['Front', 'Back'] }] });
  await f.start(2);
  await f.update('sessions', ({ sessions }) => sessions.length === 2 && sessions.every(s => s.status === 'running'));
  f.send('restart');
  assert.match((await f.h.next('error')).text, /Broken/);
  const { sessions } = await f.update('sessions', ({ sessions }) => sessions.length === 1);
  assert.deepEqual(sessions.map(s => [s.name, s.status]), [['Back', 'running']]);
  await f.h.stop(/.*Broken[^]*/);
});

test('Disconnect leaves the program running where the debugger can', async t => {
  const f = await fixture(t, [
    { name: 'Plain' }, { name: 'Can', can: { supportTerminateDebuggee: true, supportSuspendDebuggee: true } },
    { name: 'Attached', request: 'attach' },
  ]);
  const running = name => f.update('sessions', ({ sessions }) => sessions[0]?.status === 'running' && sessions[0].name === name);
  const flags = ({ sessions: [{ attached, detaches, suspends }] }) => [attached, detaches, suspends];
  await f.start(0);
  assert.deepEqual(flags(await running('Plain')), [false, false, false]);
  f.send('disconnect');
  assert.equal((await f.h.next('message')).text, 'This debugger cannot leave the program running.');
  f.send('stop');
  await f.state('idle');
  await f.start(1);
  assert.deepEqual(flags(await running('Can')), [false, true, true]);
  f.h.command('workbench.action.debug.disconnectAndSuspend');
  await f.state('idle');
  await f.start(2);
  assert.deepEqual(flags(await running('Attached')), [true, true, false]);
  f.h.command('workbench.action.debug.restart');
  await f.update('restarted');
  await running('Attached');
  f.h.command('workbench.action.debug.disconnect');
  await f.state('idle');
  assert.deepEqual((await f.seen()).seen.filter(([name]) => name.endsWith('disconnect')), [
    ['Plain disconnect', { terminateDebuggee: true }],
    ['Can disconnect', { terminateDebuggee: false, suspendDebuggee: true }],
    ['Attached disconnect', { restart: true, terminateDebuggee: false }],
    ['Attached disconnect', { terminateDebuggee: false }],
  ]);
  await f.h.stop();
});

test('a thread ends alone, and a stop says that it is one', async t => {
  const f = await fixture(t, [{ name: 'App', stops: true, can: { supportsTerminateThreadsRequest: true } }]);
  await f.start();
  let stack, threads;
  while (!stack || threads?.rows.length !== 2) {
    const { update } = await f.h.next('debug');
    if (update.kind === 'stack') stack = update;
    if (update.kind === 'threads') threads = update;
  }
  assert.equal(stack.stopped, true);
  assert.equal(threads.ends, true);
  f.send('terminateThread', { id: 2, revision: threads.revision - 1 });
  f.send('terminateThread', { id: 2, revision: threads.revision });
  await f.update('threads', ({ rows }) => rows.length === 1);
  assert.deepEqual((await f.seen()).seen.slice(1), [['App terminateThreads', { threadIds: [2] }]]);
  await f.h.stop();
});

test('the last program that ends can bring back the Explorer', async t => {
  const f = await fixture(t, [{ name: 'App' }], { settings: { 'debug.openExplorerOnEnd': true } });
  await f.start();
  await f.state('running');
  f.send('stop');
  await f.update('showExplorer');
  await f.state('idle');
  await f.h.stop();
});

test('launch.json opens at the running configuration, and is written when it is missing', async t => {
  const f = await fixture(t);
  f.send('configure');
  const open = await f.h.next('open');
  assert.equal(open.path, f.file);
  assert.equal(open.preview, false);
  const text = readFileSync(f.file, 'utf8');
  assert.match(text, /^\{\r?\n {4}\/\/ Use IntelliSense to learn/);
  assert.ok(text.includes('"name": "Suggested"') && text.includes('${file}'));
  f.h.result(open, undefined, false);
  assert.match((await f.h.next('error')).text, /Cannot open/);
  assert.ok(existsSync(f.file));
});

const failing = (mode, tasks) => ({ tasks, settings: mode ? { 'debug.onTaskErrors': mode } : undefined });
const bad = process_('Build', "console.log('test.js:1:1: error: failed'); process.exit(7)", { problemMatcher: '$gcc' });
const exits = process_('Build', 'process.exit(3)');

test('a failed task before debugging asks what to do', async t => {
  const f = await fixture(t, [{ name: 'App', preLaunchTask: 'Build' }], failing(undefined, [exits]));
  for (const [answer, starts] of [[2, false], [1, false], [0, true]]) {
    await f.start();
    f.h.result(await f.h.next('taskConfirm'), true);
    const question = await f.h.next('modalMessage');
    assert.equal(question.text, "The preLaunchTask 'Build' terminated with exit code 3.");
    assert.deepEqual(question.buttons.map(b => b.label.replace('&', '')), ['Debug Anyway', 'Show Errors', 'Always Debug Anyway', 'Abort']);
    f.h.result(question, answer);
    if (answer === 1) {
      const view = await f.h.next('nativeCommand');
      assert.equal(view.id, 'workbench.actions.view.problems');
      f.h.result(view);
    }
    if (starts) await f.state('running');
    else assert.equal((await f.seen()).live, 0);
  }
  await f.h.stop();
});

for (const [mode, starts] of [['debugAnyway', true], ['abort', false]]) {
  test('debug.onTaskErrors decides without a question: ' + mode, async t => {
    const f = await fixture(t, [{ name: 'App', preLaunchTask: 'Build' }], failing(mode, [bad]));
    f.h.send({ type: 'command', id: 'session.start', args: ['App'] });
    f.h.result(await f.h.next('taskConfirm'), true);
    assert.deepEqual(await f.h.message(), { ok: starts });
    await f.h.stop();
  });
}

test('the editors are saved before a program starts', async t => {
  const f = await fixture(t, [{ name: 'App' }]);
  const type = (path, extra) => f.h.send({ type: 'document', path, version: 2, text: 'unsaved', dirty: true, languageId: 'javascript', active: true, ...extra });
  type(f.p.path);
  f.h.send({ type: 'tabs', active: 0, tabs: [{ id: 'one', kind: 'text', title: 'Untitled-1', dirty: true }] });
  f.send('start');
  const saved = await f.h.next('saveRequest');
  assert.equal(saved.path, f.p.path);
  assert.ok(!f.h.pendingTypes().includes('pick'));
  f.h.result(saved, undefined);
  const draft = await f.h.next('saveAsRequest');
  assert.deepEqual(draft.target, { kind: 'activeDraft' });
  // Without a place for the new text the program starts all the same.
  f.h.result(draft, undefined, false);
  await f.state('running');
  // An extension can leave the editors alone.
  f.h.send({ type: 'command', id: 'session.start', args: ['App', { suppressSaveBeforeStart: true }] });
  assert.deepEqual(await f.h.message(), { ok: true });
  assert.ok(!f.h.pendingTypes().includes('saveRequest'));
  await f.h.stop();
});

test('debug.saveBeforeStart can depend on the language', async t => {
  const f = await fixture(t, [{ name: 'App' }], { settings: { '[javascript]': { 'debug.saveBeforeStart': 'none' } } });
  f.h.send({ type: 'document', path: f.p.path, version: 2, text: 'unsaved', dirty: true, languageId: 'javascript', active: true });
  f.send('start');
  await f.state('running');
  assert.ok(!f.h.pendingTypes().includes('saveRequest'));
  await f.h.stop();
});

test('the console learns where text comes from, and copies the whole value of an answer', async t => {
  const f = await fixture(t, [{ name: 'App', stops: true, can: { supportsClipboardContext: true },
    answers: { repl: 'a long…', clipboard: 'a long value' } }, { name: 'Plain', stops: true }]);
  // The console takes expressions once the frame of the stop is there.
  const paused = async () => {
    const { context } = await f.update('stack');
    return (await f.update('console', update => update.context === context)).context;
  };
  await f.start();
  const context = await paused();
  const print = async (...bodies) => {
    f.h.send({ type: 'command', id: 'session.print', args: bodies });
    const rows = [];
    for (const _ of bodies) {
      const { text, stream, group } = await f.update('output');
      rows.push([text, stream, group]);
    }
    return rows;
  };
  assert.deepEqual(await print({ output: 'a' }, { output: 'b', category: 'stderr' }, { output: 'c', category: 'console' },
    { output: 'd', category: 'important', group: 'startCollapsed' }, { group: 'end' }, { output: 'e', group: 'other' }), [
    ['a', 'stdout', undefined], ['b', 'stderr', undefined], ['c', 'console', undefined],
    ['d', 'stdout', 'startCollapsed'], ['', 'stdout', 'end'], ['e', 'stdout', undefined],
  ]);
  f.send('repl', { context, expression: 'text' });
  assert.equal((await f.update('output')).input, true);
  assert.equal((await f.update('output')).expression, 'text');
  const copy = async data => {
    f.send('copyValue', { view: 'console', expression: 'text', value: 'a long…', ...data });
    return (await f.update('copy')).text;
  };
  assert.equal(await copy({ context }), 'a long value');
  // The program went on, so the value can be another one now.
  assert.equal(await copy({ context: 'old' }), 'a long…');
  await f.start(1);
  assert.equal(await copy({ context: await paused() }), 'a long…');
  await f.h.stop();
});

test('breakpoints show where the debugger has set them, and move with the text', async t => {
  const moves = { 3: { line: 4, column: 7 }, 9: { verified: false, line: 1, message: 'No code' } };
  const f = await fixture(t, [{ name: 'App', moves }]);
  const { path } = f.p;
  const row = (id, line) => ({ id, path, line, enabled: true });
  f.send('points', { added: [row('a', 3), row('b', 5), row('c', 9)] });
  await f.start();
  const bound = await f.update('points', u => u.points.every(point => point.verified !== undefined));
  assert.deepEqual(bound.points.map(({ line, verified, bound, message }) => [line, verified, bound, message]), [
    [3, true, { line: 4, column: 7 }, undefined],
    [5, true, { line: 5 }, undefined],
    [9, false, undefined, 'No code'],
  ]);
  const seen = async () => {
    f.h.command('session.seen');
    const { seen } = await f.h.message();
    return seen.filter(([name]) => name.endsWith('setBreakpoints')).map(([, args]) => args);
  };
  assert.deepEqual(await seen(), [{ lines: [3, 5, 9] }]);
  // A line was added above two of them. The program has the old text until the file is saved.
  f.send('move', { path, points: [row('b', 6), row('c', 10)], later: true });
  assert.deepEqual((await f.update('points')).points.map(point => point.line), [3, 6, 10]);
  assert.deepEqual(await seen(), []);
  f.h.send({ type: 'save', path });
  await f.update('points', u => u.points[2].verified);
  assert.deepEqual(await seen(), [{ lines: [3, 6, 10], modified: true }]);
  f.h.send({ type: 'save', path });
  // Another program has changed the file.
  f.send('move', { path, points: [row('a', 2)], later: false });
  await f.update('points', u => u.points[0].bound?.line === 2);
  assert.deepEqual(await seen(), [{ lines: [2, 6, 10] }]);
  f.send('stop');
  await f.state('idle');
  await f.h.stop();
});

test('with several programs a breakpoint stays where it was set, unless they agree', () => {
  const at = (line, verified = true) => ({ verified, line });
  assert.deepEqual(merged([at(1, false), at(4)]), at(4));
  assert.deepEqual(merged([at(4), at(4)]), at(4));
  assert.equal(merged([at(4), at(5)]), undefined);
  assert.deepEqual(merged([at(1, false), at(2, false)]), at(1, false));
  assert.equal(merged([]), undefined);
});

test('the call stack says why a program stopped and which frames do not matter', async t => {
  const source = (name, more) => ({ name, path: resolve(name), ...more });
  const frame = (id, more) => ({ id, name: 'f' + id, line: 3, column: 1, ...more });
  const frames = [
    frame(1, { source: source('a.js', { presentationHint: 'deemphasize', origin: 'library' }) }),
    frame(2, { source: source('b.js', { name: 'src/b.js' }), column: 0 }),
    frame(3, { source: source('c.js', { presentationHint: 'deemphasize' }), presentationHint: 'normal' }),
    frame(4, { source: source('d.js'), presentationHint: 'subtle' }),
    frame(5, { presentationHint: 'label' }),
  ];
  const f = await fixture(t, [{ name: 'App', stops: true, frames }, { name: 'Other', stops: true, stopped: { description: 'Paused at the start' } }]);
  await f.start();
  assert.equal((await f.state('paused')).words, 'Paused on entry');
  const { rows } = await f.update('threads', u => u.rows.some(row => row.paused));
  assert.deepEqual(rows.filter(row => row.paused).map(row => row.reason), ['Paused on entry']);
  const { frames: shown, selected } = await f.update('stack');
  assert.equal(selected, 2);
  assert.deepEqual(shown.map(({ quiet, label, skip, place, origin, hasColumn }) => [quiet, label, skip, place, origin, hasColumn]), [
    [true, false, true, 'a.js', 'library', true],
    [false, false, false, 'src/b.js', undefined, false],
    [false, false, false, 'c.js', undefined, true],
    [true, false, true, 'd.js', undefined, true],
    [false, true, true, undefined, undefined, true],
  ]);
  f.send('stop');
  await f.state('idle');
  await f.start(1);
  assert.equal((await f.state('paused')).words, 'Paused at the start');
  f.send('stop');
  await f.state('idle');
  await f.h.stop();
});
