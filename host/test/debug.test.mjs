import assert from 'node:assert/strict';
import { test } from 'node:test';
import { copyFileSync, mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const extension = resolve('../examples/counter-debug');

async function setup(t) {
  const projectInfo = project(t);
  const path = join(projectInfo.root, 'demo.counter');
  mkdirSync(join(projectInfo.root, '.vscode'));
  copyFileSync(join(extension, '.vscode/launch.json'), join(projectInfo.root, '.vscode/launch.json'));
  copyFileSync(join(extension, 'demo.counter'), path);
  const h = await launch(t, projectInfo, extension);
  const updates = [];
  const action = (action, data = {}) => h.send({ type: 'debug', action, file: path, ...data });
  async function until(kind, matches = () => true) {
    for (;;) {
      const index = updates.findIndex(u => u.kind === kind && matches(u));
      if (index >= 0) return updates.splice(index, 1)[0];
      updates.push((await h.next('debug')).update);
    }
  }
  return { h, path, action, until, projectInfo };
}

test('stdio debug adapter, launch.json, source breakpoints, stack, variables and lifecycle', async t => {
  const { h, path, action, until } = await setup(t);
  action('toggle', { path, line: 3 });
  assert.equal((await until('points')).points[0].line, 3);
  action('start');
  const picker = await h.next('pick');
  assert.equal(picker.items[0].label, 'Debug Counter');
  h.result(picker, 0);
  await until('output', u => u.text.includes('Counter started'));
  await until('points', u => u.points[0]?.verified);
  const stack = await until('stack');
  assert.equal(stack.frames[0].path, path);
  assert.equal(stack.frames[0].line, 1);
  const locals = () => until('variables', u => u.parent === 1);
  assert.equal((await locals()).items[0].value, '0');
  h.command('counter.inspect');
  assert.deepEqual(await h.message(), { name: 'Debug Counter', value: 0, breakpoints: 1, frame: 7 });
  action('next');
  assert.equal((await until('stack')).frames[0].line, 2);
  assert.equal((await locals()).items[0].value, '2');
  action('continue');
  await until('state', u => u.reason === 'breakpoint');
  assert.equal((await until('stack')).frames[0].line, 3);
  assert.equal((await locals()).items[0].value, '7');
  action('evaluate');
  h.result(await h.next('pick'), 'count');
  await until('output', u => u.text === '7');
  action('toggle', { path, line: 3 });
  await until('points', u => u.points.length === 0);
  action('continue');
  await until('output', u => u.text.includes('Counter printed 4'));
  await until('output', u => u.text.includes('Counter ended'));
  await until('state', u => u.status === 'idle');
  await h.stop();
});

test('Counter hovers and native inline labels show the current count on each step', async t => {
  const { h, path, action, until } = await setup(t);
  h.send({ type: 'document', path, text: 'add 2\nadd 5\nprint\nsub 3\nprint\n', version: 1, active: true,
    dirty: false, languageId: 'counter', activePosition: { line: 0, character: 0 } });
  action('start');
  h.result(await h.next('pick'), 0);
  for (const [line, expected] of [[0, 0], [1, 2]]) {
    if (line) action('next');
    const { context } = await until('stack');
    h.send({ type: 'language', feature: 'hover', id: line + 1, path, version: 1,
      position: { line, character: 0 }, debugContext: context });
    const result = await h.next('lookup');
    assert.equal(result.debugContext, context);
    assert.equal(result.hovers[0].range.end.character, 3);
    assert.ok(result.markdown.includes('count: number = ' + expected));
    while (!(await h.next('refreshInlayHints')).enabled) { /* wait for this stop */ }
    h.send({ type: 'inlayHints', session: line + 1, path, version: 1,
      start: { line: 0, character: 0 }, end: { line: 5, character: 0 }, debugContext: context });
    assert.deepEqual((await h.next('inlayHints')).items,
      [{ label: 'count = ' + expected, paddingLeft: true, position: { line, character: 5 } }]);
  }
  await h.stop();
});

test('Counter steps back and replays a hit-count breakpoint with restored locals', async t => {
  const { h, path, action, until } = await setup(t);
  action('edit', { path, line: 3, field: 'hitCondition', value: '1' });
  action('start');
  h.result(await h.next('pick'), 0);
  await until('threads', u => u.stepBack);
  const stopped = async (reason, line, count) => {
    await until('state', u => u.reason === reason);
    assert.equal((await until('stack')).frames[0].line, line);
    assert.equal((await until('variables', u => u.parent === 1)).items[0].value, String(count));
  };
  await stopped('entry', 1, 0);
  action('continue');
  await stopped('breakpoint', 3, 7);
  action('next');
  await stopped('step', 4, 7);
  action('next');
  await stopped('step', 5, 4);
  action('reverseContinue');
  await stopped('breakpoint', 3, 7);
  action('stepBack');
  await stopped('step', 2, 2);
  action('reverseContinue');
  await stopped('entry', 1, 0);
  action('continue');
  await stopped('breakpoint', 3, 7);
  await h.stop();
});

test('extension-initiated debugging always waits for a picker and respects cancellation', async t => {
  const { h, path, action, until } = await setup(t);
  h.send({ type: 'document', path, text: 'add 2', version: 1, languageId: 'counter', active: true, dirty: false });
  h.command('counter.start');
  const first = await h.next('pick');
  assert.equal(first.items[0].label, 'Debug active counter');
  h.result(first, null, false);
  h.command('counter.inspect');
  assert.deepEqual(await h.message(), { breakpoints: 0 });
  h.command('counter.start');
  h.result(await h.next('pick'), 0);
  await until('stack');
  action('stop');
  await until('state', u => u.status === 'idle');
  await h.stop();
});

test('debug command variables require explicit approval before command or adapter startup', async t => {
  const { h, action, projectInfo } = await setup(t);
  writeFileSync(join(projectInfo.root, '.vscode/launch.json'), JSON.stringify({ configurations: [{
    name: 'Needs approval', type: 'counter', request: 'launch', program: '${command:counter.start}',
  }] }));
  action('start');
  h.result(await h.next('pick'), 0);
  const review = await h.next('taskConfirm');
  assert.equal(review.inputCommand, true);
  assert.equal(review.command[0], 'counter.start');
  assert.equal(JSON.parse(review.command[1]).program, '${command:counter.start}');
  h.result(review, false);
  h.command('counter.inspect');
  assert.deepEqual(await h.message(), { breakpoints: 0 });
  await h.stop();
});

test('inline descriptor, initial config provider, extension source breakpoints and adapter tracker', async t => {
  const info = project(t);
  const h = await launch(t, info, resolve('test/inline-debug'));
  const until = async (kind, matches) => {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === kind && matches(update)) return;
    }
  };
  h.send({ type: 'debug', action: 'start', file: info.path });
  const picker = await h.next('pick');
  assert.equal(picker.items[0].label, 'Initial configuration');
  await until('points', u => u.points[0]?.line === 2);
  h.result(picker, 0);
  await until('output', u => u.text === info.path);
  h.command('inline.inspect');
  assert.deepEqual(await h.message(), { line: 2, verified: true });
  await until('points', u => u.points.length === 0);
  h.send({ type: 'debug', action: 'stop' });
  await until('output', u => u.text.includes('Tracker stopped'));
  await until('state', u => u.status === 'idle');
  await h.stop();
});

test('step in and out, continue and pause a running process', async t => {
  const { h, path, action, until } = await setup(t);
  writeFileSync(path, 'add 1\n'.repeat(200));
  action('start');
  h.result(await h.next('pick'), 0);
  const stopped = async reason => {
    await until('state', u => u.reason === reason);
    return (await until('variables', u => u.parent === 1)).items[0].value;
  };
  assert.equal(await stopped('entry'), '0');
  action('stepIn');
  assert.equal(await stopped('step'), '1');
  action('stepOut');
  assert.equal(await stopped('step'), '2');
  action('continue');
  action('pause');
  assert.ok(Number(await stopped('pause')) >= 3);
  action('stop');
  await until('state', u => u.status === 'idle');
  await h.stop();
});

test('failed launch tears down the session, another launch works and EOF closes a paused adapter', async t => {
  const { h, action, until, projectInfo, path } = await setup(t);
  const launchFile = join(projectInfo.root, '.vscode/launch.json');
  writeFileSync(launchFile, JSON.stringify({ configurations: [
    { name: 'Invalid request', type: 'counter', request: 'attach', program: path },
  ] }));
  action('start');
  h.result(await h.next('pick'), 0);
  assert.equal((await h.next('error')).text, 'Unsupported request: attach');
  await until('output', u => u.text.includes('Counter ended'));
  await until('state', u => u.status === 'idle');
  copyFileSync(join(extension, '.vscode/launch.json'), launchFile);
  action('start');
  h.result(await h.next('pick'), 0);
  await until('stack');
  await h.stop('Error: Unsupported request: attach');
});

test('conditional breakpoints, hit counts and logpoints survive synchronization and live edits', async t => {
  const { h, path, action, until } = await setup(t);
  const points = [
    { id: 'a', path, line: 2, enabled: true, condition: 'count > 5' },
    { id: 'b', path, line: 3, enabled: true, hitCondition: '2' },
    { id: 'c', path, line: 4, enabled: true, condition: 'count == 7', hitCondition: '1', logMessage: 'value {count}' },
    { id: 'd', path, line: 5, enabled: true, condition: 'count == 4' },
  ];
  action('sync', { points });
  assert.deepEqual((await until('points')).points, points);
  action('start');
  h.result(await h.next('pick'), 0);
  await until('points', u => u.points.every(p => p.verified));
  await until('stack');
  action('edit', { path, line: 4, field: 'logMessage', value: 'before subtraction = {count}' });
  const update = await until('points', u => u.points[2]?.verified && u.points[2].logMessage?.startsWith('before'));
  assert.equal(update.points[2].hitCondition, '1');
  assert.equal(update.points[2].condition, 'count == 7');
  action('continue');
  await until('output', u => u.text.includes('before subtraction = 7'));
  assert.equal((await until('stack')).frames[0].line, 5);
  action('edit', { path, line: 4, field: 'logMessage', value: '' });
  await until('points', u => u.points[2]?.verified && !u.points[2].logMessage);
  action('stop');
  await until('state', u => u.status === 'idle');
  await h.stop();
});

test('editing an extension point preserves identity and never downgrades unsupported logpoints', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test/inline-debug'));
  const points = async matches => {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === 'points' && matches(update.points[0])) return;
    }
  };
  h.send({ type: 'debug', action: 'start', file: p.path });
  const picker = await h.next('pick');
  await points(bp => bp?.line === 2);
  h.result(picker, 0);
  await points(bp => bp?.verified);
  h.send({ type: 'debug', action: 'edit', path: p.path, line: 2, field: 'logMessage', value: 'message' });
  await points(bp => bp?.verified === false && bp.message === 'Breakpoints of this type are not supported by the debugger');
  h.command('inline.changes');
  assert.deepEqual(await h.message(), { changed: true, logMessage: 'message' });
  await h.stop();
});

test('watch and set values are scoped to one stop, selected frame and debug session', async t => {
  const { h, action, until } = await setup(t);
  action('start');
  h.result(await h.next('pick'), 0);
  const frame = async count => {
    const frame = await until('stack');
    const locals = await until('variables', update => update.parent === 1);
    assert.equal(locals.items[0].value, String(count));
    assert.equal(locals.items[0].editable, true);
    return frame.context;
  };
  const watch = async (context, expression = 'count') => {
    action('watch', { context, expression });
    const update = await until('watch');
    assert.equal(update.context, context);
    assert.equal(update.item.name, expression);
    return update.item;
  };
  const initial = await frame(0);
  assert.equal((await watch(initial)).value, '0');
  const invalid = await watch(initial, 'missing');
  assert.equal(invalid.failed, true);
  assert.match(invalid.value, /Only count/);
  action('setValue', { context: initial, parent: 1, name: 'count', value: '40' });
  const edited = await frame(40);
  assert.notEqual(initial, edited);
  assert.equal((await watch(edited)).editable, true);
  action('setValue', { context: edited, name: 'count', value: '50' });
  const updated = await frame(50);
  action('next');
  const stepped = await frame(52);
  assert.notEqual(updated, stepped);
  action('setValue', { context: updated, parent: 1, name: 'count', value: '999' });
  action('watch', { context: updated, expression: 'count' });
  assert.equal((await watch(stepped)).value, '52');
  action('stop');
  await until('state', u => u.status === 'idle');
  await h.stop();
});

test('adapter assignment errors leave the paused frame and its variables intact', async t => {
  const { h, action, until } = await setup(t);
  action('start');
  h.result(await h.next('pick'), 0);
  const { context } = await until('stack');
  await until('variables', u => u.parent === 1);
  action('setValue', { context, parent: 1, name: 'count', value: 'bad' });
  assert.match((await h.next('error')).text, /Set count to a safe integer/);
  action('watch', { context, expression: 'count' });
  assert.equal((await until('watch')).item.value, '0');
  action('stop');
  await until('state', u => u.status === 'idle');
  await h.stop('Error: Set count to a safe integer');
});

test('frame changes discard stale evaluations and use evaluateName with setExpression-only adapters', async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/launch.json'), JSON.stringify({ configurations: [
    { name: 'Frames', request: 'launch', type: 'inline', program: p.path, watchFrames: true },
  ] }));
  const h = await launch(t, p, resolve('test/inline-debug'));
  const action = (action, fields) => h.send({ type: 'debug', action, file: p.path, ...fields });
  async function until(kind, matches = () => true) {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === kind && matches(update)) return update;
    }
  }
  action('start');
  h.result(await h.next('pick'), 0);
  const first = await until('stack');
  assert.equal(first.selected, 0);
  action('watch', { context: first.context, expression: 'obj' });
  action('frame', { id: 1 });
  const second = await until('stack');
  assert.equal(second.selected, 1);
  const { items } = await until('variables', u => u.parent === 1);
  assert.deepEqual(items.map(item => item.editable), [true, false, false]);
  action('watch', { context: second.context, expression: 'obj' });
  const row = await until('watch');
  assert.equal(row.context, second.context);
  assert.equal(row.item.value, 'watch:original');
  assert.equal(row.item.reference, 2);
  action('variables', { id: row.item.reference });
  await until('variables', u => u.parent === 2);
  action('setValue', { context: second.context, parent: 2, name: 'x', value: '42' });
  const updated = await until('stack');
  assert.equal(updated.selected, 1);
  assert.equal((await until('variables', u => u.parent === 1)).items[0].value, '1:obj.x:42');
  action('stop');
  await until('state', u => u.status === 'idle');
  await h.stop();
});

test('restored function breakpoint survives file remaps, verifies live edits and stops at a matching hit', async t => {
  const { h, path, action, until } = await setup(t);
  const bp = { id: 'restored', functionName: 'missing', enabled: true, condition: 'count > 1', hitCondition: '2' };
  action('restoreFunctions', { functions: [bp] });
  assert.deepEqual((await until('points')).functions, [bp]);
  action('sync', { points: [{ path, line: 2, enabled: false }] });
  assert.deepEqual((await until('points')).functions, [bp]);
  action('start');
  h.result(await h.next('pick'), 0);
  await until('stack');
  await until('points', u => u.functions[0].message === 'Unknown counter function');
  const edit = (field, value) => action('function', { id: bp.id, field, value });
  edit('functionName', ' print ');
  const updated = await until('points', u => u.functions[0].verified);
  assert.deepEqual(updated.functions[0], { ...bp, functionName: 'print', verified: true });
  action('continue');
  await until('state', u => u.reason === 'function breakpoint');
  assert.equal((await until('stack')).frames[0].line, 5);
  edit('hitCondition', '');
  await until('points', u => u.functions[0].verified && !u.functions[0].hitCondition);
  edit('enabled');
  await until('points', u => !u.functions[0].enabled);
  edit('enabled');
  await until('points', u => u.functions[0].verified && !u.functions[0].hitCondition);
  action('points', { removed: [bp.id] });
  await until('points', u => u.functions.length === 0 && u.points.length === 1);
  action('stop');
  await until('state', u => u.status === 'idle');
  await h.stop();
});

test('extension function breakpoints honor adapter capabilities, binding events and stable identities', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test/inline-debug'));
  async function until(kind, matches) {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === kind && matches(update)) return update;
    }
  }
  const inspect = async () => {
    h.command('inline.functions');
    return h.message();
  };
  h.send({ type: 'debug', action: 'start', file: p.path });
  h.result(await h.next('pick'), 0);
  await until('state', u => u.status === 'running');
  h.command('inline.addFunctions');
  const { functions } = await until('points', u =>
    u.functions.length === 4 && u.functions.every(bp => bp.verified === false && /^Function breakpoints not supported/.test(bp.message)));
  assert.deepEqual((await inspect()).requests, []);
  h.command('inline.enableFunctions');
  const enabled = await until('points', u => u.functions[0]?.verified);
  for (const bp of enabled.functions.slice(1, 4)) assert.match(bp.message, /^Breakpoints of this type are not supported/);
  const id = functions[0].id;
  h.send({ type: 'debug', action: 'function', id, field: 'functionName', value: 'updated' });
  await until('points', u => u.functions[0]?.verified && u.functions[0].functionName === 'updated');
  assert.deepEqual(await inspect(), {
    names: ['updated', 'conditional', 'counted', 'logged'], changed: true,
    requests: [[{ name: 'entry' }], [{ name: 'updated' }]], protocol: { id: 0, verified: true },
  });
  h.command('inline.unbindFunction');
  await until('points', u => u.functions[0].message === 'Symbol unloaded');
  assert.equal((await inspect()).protocol.verified, false);
  h.command('inline.removeFunctions');
  await until('points', u => !u.functions.length && u.points.length === 1);
  assert.deepEqual((await inspect()).requests.at(-1), []);
  h.send({ type: 'debug', action: 'function', field: 'functionName', value: 'native' });
  await until('points', u => u.functions[0]?.verified);
  assert.deepEqual((await inspect()).names, ['native']);
  await h.stop();
});

test('function breakpoint errors stay visible and late responses cannot invalidate a newer binding', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test/inline-debug'));
  async function until(kind, matches) {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === kind && matches(update)) return update;
    }
  }
  const names = [
    { id: 'a', functionName: 'keep', enabled: true },
    { id: 'b', functionName: 'rejected', enabled: true },
  ];
  h.send({ type: 'debug', action: 'restoreFunctions', functions: names });
  h.send({ type: 'debug', action: 'start', file: p.path });
  h.result(await h.next('pick'), 0);
  await until('state', u => u.status === 'running');
  h.command('inline.enableFunctions');
  await until('points', u => u.functions.every(bp => !bp.verified && bp.message === 'Invalid symbol'));
  const rename = value => h.send({ type: 'debug', action: 'function', id: 'b', field: 'functionName', value });
  rename('delayed');
  await until('output', u => u.text === 'Waiting for symbols');
  rename('bound');
  await until('points', u => u.functions.every(bp => bp.verified));
  h.command('inline.functions');
  const status = await h.message();
  assert.deepEqual(status.names, ['keep', 'bound']);
  assert.equal(status.protocol.verified, true);
  await h.stop();
});

test('data breakpoints use the adapter access types, bind independently of functions and stop on a matching write', async t => {
  const { h, action, until } = await setup(t);
  action('function', { field: 'functionName', value: 'print' });
  action('start');
  h.result(await h.next('pick'), 0);
  await until('dataSupport', u => u.supported);
  const first = await until('stack');
  await until('variables', u => u.parent === 1);
  const add = () => action('dataInfo', { context: first.context, parent: 1, name: 'count' });
  add();
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(i => i.label), ['Break on Value Change', 'Break on Value Read', 'Break on Value Access']);
  h.result(pick, 0);
  const bound = await until('points', u => u.data[0]?.verified);
  const [point] = bound.data;
  assert.equal(point.label, 'count');
  assert.equal(point.accessType, 'write');
  assert.equal(point.debugType, 'counter');
  assert.equal(point.canPersist, true);
  assert.equal(bound.functions[0].verified, true);
  const edit = (field, value) => action('data', { id: point.id, field, value });
  edit('enabled');
  await until('points', u => u.data[0]?.enabled === false);
  add();
  h.result(await h.next('pick'), 0);
  await until('points', u => u.data.length === 1 && u.data[0].id === point.id && u.data[0].verified);
  edit('condition', 'bad condition');
  await until('points', u => u.data[0]?.verified === false && /Compare count/.test(u.data[0].message));
  edit('condition', 'count > 1');
  await until('points', u => u.data[0]?.verified && u.data[0].condition === 'count > 1');
  edit('hitCondition', '2');
  await until('points', u => u.data[0]?.verified && u.data[0].hitCondition === '2');
  action('continue');
  await until('state', u => u.reason === 'data breakpoint');
  assert.equal((await until('stack')).frames[0].line, 3);
  assert.equal((await until('variables', u => u.parent === 1)).items[0].value, '7');
  action('points', { removed: [point.id] });
  await until('points', u => !u.data.length && u.functions[0]?.verified);
  action('continue');
  await until('state', u => u.reason === 'function breakpoint');
  assert.equal((await until('stack')).frames[0].line, 5);
  action('stop');
  await until('state', u => u.status === 'idle');
  await h.stop();
});

test('data breakpoint access choice is dismissed on step, and canceled and stale choices never bind', async t => {
  const { h, action, until } = await setup(t);
  action('start');
  h.result(await h.next('pick'), 0);
  const frame = await until('stack');
  await until('variables', u => u.parent === 1);
  const add = context => action('dataInfo', { context, parent: 1, name: 'count' });
  add(frame.context);
  const cancel = await h.next('pick');
  h.result(cancel, null, false);
  add(frame.context);
  const picker = await h.next('pick');
  action('next');
  assert.equal((await h.next('dismissPick')).requestId, picker.requestId);
  h.result(picker, 0);
  const next = await until('stack');
  await until('variables', u => u.parent === 1);
  add(frame.context);
  action('watch', { context: next.context, expression: 'count' });
  assert.equal((await until('watch')).item.evaluated, true);
  action('dataInfo', { context: next.context, name: 'count' });
  h.result(await h.next('pick'), 1);
  const { data } = await until('points', u => u.data[0]?.verified);
  assert.equal(data.length, 1);
  assert.equal(data[0].accessType, 'read');
  action('continue');
  await until('state', u => u.reason === 'data breakpoint');
  assert.equal((await until('stack')).frames[0].line, 3);
  action('continue');
  await until('state', u => u.reason === 'data breakpoint');
  assert.equal((await until('stack')).frames[0].line, 4);
  action('stop');
  await until('state', u => u.status === 'idle');
  await until('points', u => u.data[0]?.accessType === 'read' && u.data[0].verified == null);
  await h.stop();
});

test('restoring data breakpoints drops transient IDs and never binds IDs to a different debugger', async t => {
  const { h, action, until } = await setup(t);
  const bp = { id: 'persistent', label: 'count', enabled: true, dataId: 'counter:count', debugType: 'counter',
    canPersist: true, condition: 'count > 2', hitCondition: '1', accessType: 'readWrite' };
  action('restoreData', { data: [
    bp, { ...bp, id: 'transient', canPersist: false }, { ...bp, id: 'other', debugType: 'other' },
    { ...bp, id: 'invalid', accessType: 'other' },
  ] });
  assert.deepEqual((await until('points')).data.map(p => p.id), ['persistent', 'other']);
  action('start');
  h.result(await h.next('pick'), 0);
  const bound = await until('points', u => u.data[0].verified);
  assert.equal(bound.data[1].verified, undefined);
  await until('stack');
  action('continue');
  await until('state', u => u.reason === 'data breakpoint');
  assert.equal((await until('stack')).frames[0].line, 3);
  action('stop');
  await until('state', u => u.status === 'idle');
  await h.stop();
});

test('data IDs respect capability changes, adapters with no access list and the extension breakpoint lifecycle', async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/launch.json'), JSON.stringify({ configurations: [
    { name: 'Frames', request: 'launch', type: 'inline', program: p.path, watchFrames: true },
  ] }));
  const h = await launch(t, p, resolve('test/inline-debug'));
  const action = (action, fields) => h.send({ type: 'debug', action, file: p.path, ...fields });
  async function until(kind, matches = () => true) {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === kind && matches(update)) return update;
    }
  }
  async function inspect() {
    h.command('inline.data');
    return h.message();
  }
  action('restoreData', { data: [{ id: 'old', dataId: 'old', debugType: 'inline', label: 'unbound', canPersist: true,
    enabled: true, condition: 'x > 2', hitCondition: '3' }] });
  action('start');
  h.result(await h.next('pick'), 0);
  await until('dataSupport', u => !u.supported);
  await until('points', u => /^Data breakpoints not supported/.test(u.data[0]?.message));
  const { context } = await until('stack');
  await until('variables', u => u.parent === 1);
  const add = name => action('dataInfo', { context, parent: 1, name });
  add('x');
  const initial = await inspect();
  assert.deepEqual(initial.requests, []);
  assert.deepEqual(initial.points, [{ dataId: 'old', enabled: true, condition: 'x > 2', hitCondition: '3' }]);
  h.command('inline.enableData');
  await until('dataSupport', u => u.supported);
  await until('points', u => /^Breakpoints of this type are not supported/.test(u.data[0]?.message));
  h.command('inline.removeData');
  await until('points', u => !u.data.length);
  add('constant');
  assert.equal((await h.next('message')).text, 'Cannot bind constant');
  add('x');
  const { data } = await until('points', u => u.data[0]?.verified);
  assert.equal(data[0].canPersist, false);
  assert.equal(data[0].accessType, undefined);
  const bound = await inspect();
  assert.deepEqual(bound.requests.slice(-2), [{ variablesReference: 1, name: 'x' }, [{ dataId: 'transient' }]]);
  assert.deepEqual(bound.protocol, { id: 0, verified: true });
  action('data', { id: data[0].id, field: 'hitCondition', value: '10' });
  await until('points', u => /^Breakpoints of this type are not supported/.test(u.data[0]?.message));
  const updated = await inspect();
  assert.equal(updated.changed, true);
  assert.deepEqual(updated.points, [{ dataId: 'transient', hitCondition: '10', enabled: true }]);
  assert.deepEqual(updated.requests.at(-1), []);
  action('stop');
  await until('state', u => u.status === 'idle');
  await until('points', u => !u.data.length);
  assert.deepEqual((await inspect()).points, []);
  await h.stop();
});
