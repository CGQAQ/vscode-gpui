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

test('a command chooses how a value stops the program', async t => {
  const { h, action, until, start, stop, requests, seen } = await setup(t);
  const { context } = await start();
  const { parent } = await until('variables', u => u.parent === 1);
  action('dataInfo', { context, parent, name: 'a', accessType: 'readWrite' });
  const [point] = (await until('points', u => u.data[0]?.verified)).data;
  assert.deepEqual([point.label, point.accessType, point.dataId], ['a', 'readWrite', '0x2000']);
  assert.deepEqual((await requests('setDataBreakpoints')).at(-1).breakpoints, [{ dataId: '0x2000', accessType: 'readWrite' }]);
  action('continue');
  await until('state', u => u.reason === 'data breakpoint');
  assert.equal(seen.find(update => update.kind === 'dataSupport').bytes, true);
  await stop();
  await h.stop();
});

test('a breakpoint for memory gets a new ID in each program and can move', async t => {
  const { h, action, until, start, stop, requests } = await setup(t);
  await start();
  action('memoryPoint', { address: '0x2000', bytes: 4 });
  const pick = await h.next('pick');
  assert.equal(pick.placeholder, 'Select the access type to monitor');
  assert.deepEqual(pick.items.map(item => [item.label, item.description]),
    [['read', 'Break on Value Read'], ['write', 'Break on Value Change'], ['readWrite', 'Break on Value Access']]);
  h.result(pick, 1);
  const [point] = (await until('points', u => u.data[0]?.verified)).data;
  assert.deepEqual([point.label, point.address, point.bytes, point.accessType, point.canPersist], ['0x2000', '0x2000', 4, 'write', true]);
  action('data', { id: point.id, field: 'condition', value: 'a > 5' });
  await until('points', u => u.data[0]?.condition && u.data[0].verified);
  action('continue');
  await until('state', u => u.reason === 'data breakpoint');
  const found = await requests('dataBreakpointInfo', 'setDataBreakpoints');
  assert.equal(found.filter(args => args.asAddress).length, 1);
  assert.deepEqual(found.at(-1).breakpoints, [{ dataId: '0x2000+4', accessType: 'write', condition: 'a > 5' }]);

  // No memory: the old one stays.
  action('memoryPoint', { id: point.id, address: '0x99', bytes: 1 });
  const { text } = await h.next('error');
  assert.equal(text, 'Failed to set data breakpoint at 0x99: No memory at 0x99');
  action('memoryPoint', { id: point.id, address: '0x2004', bytes: 2 });
  h.result(await h.next('pick'), 2);
  const { data } = await until('points', u => u.data[0]?.address === '0x2004' && u.data[0].verified);
  assert.equal(data.length, 1);
  assert.deepEqual([data[0].bytes, data[0].accessType, data[0].condition], [2, 'readWrite', 'a > 5']);
  await stop();

  await start();
  const again = await requests('dataBreakpointInfo', 'setDataBreakpoints');
  assert.deepEqual(again[0], { name: '0x2004', bytes: 2, asAddress: true });
  assert.deepEqual(again.at(-1).breakpoints, [{ dataId: '0x2004+2', accessType: 'readWrite', condition: 'a > 5' }]);
  await stop();
  await h.stop();
});

test('a program goes on with the breakpoints that were changed just before', async t => {
  const { h, program, action, until, start, stop } = await setup(t, { text: 'set a 5\nadd a 2\nset b 1\nnop\n' });
  action('points', { added: [{ id: 'end', path: program, line: 4, enabled: true }] });
  await start();
  // The debugger has to find the memory before it can have the breakpoint.
  const point = { id: 'a', debugType: 'machine', dataId: '0x2000+4', address: '0x2000', bytes: 4, label: '0x2000', accessType: 'write',
    enabled: true, canPersist: true };
  action('restoreData', { data: [point] });
  action('continue');
  await until('state', u => u.status === 'paused' && u.reason === 'data breakpoint');
  // The next line writes to the same place.
  action('data', { id: 'a', field: 'remove' });
  action('continue');
  assert.equal((await until('state', u => u.status === 'paused')).reason, 'breakpoint');
  await stop();
  await h.stop();
});

test('a debugger without breakpoints for bytes says so', async t => {
  const { h, action, start, stop, seen } = await setup(t, { caps: { supportsDataBreakpointBytes: false } });
  action('restoreData', { data: [{ id: 'm', debugType: 'machine', label: '0x2000', dataId: '0x2000', address: '0x2000', bytes: 4, canPersist: true, enabled: true }] });
  await start();
  const { data } = seen.findLast(update => update.kind === 'points');
  assert.equal(data[0].message, 'Session does not support breakpoints with bytes');
  await stop();
  await h.stop();
});

test('instructions come with their source, and breakpoints stop at them', async t => {
  const { h, program, action, until, start, stop, requests } = await setup(t, { text: 'set a 5\nadd a 2\nprint a\nnop\n' });
  const { frames } = await start();
  assert.deepEqual(frames.map(frame => frame.instruction), ['0x1000', '0x0f08']);
  assert.equal((await until('frameSupport')).disassembly, true);
  action('disassemble', { id: 1, reference: '0x1000', first: -2, count: 6 });
  const { id, base, items } = await until('instructions');
  assert.deepEqual([id, base, items.length], [1, '0x1000', 6]);
  assert.deepEqual(items[1], { step: -1, address: '0x0ffc', bytes: 'e1 00 00 fc', text: 'nop' });
  assert.deepEqual(items[2], { step: 0, address: '0x1000', bytes: 'e1 00 00 00', text: 'mov r0, #5', path: program, line: 1 });
  assert.deepEqual(items.slice(3).map(item => [item.step, item.line]), [[1, 1], [2, 2], [3, 2]]);

  action('toggleInstruction', { reference: '0x1000', offset: 12, address: '0x100c' });
  const [point] = (await until('points', u => u.instructions[0]?.verified)).instructions;
  assert.equal(point.address, '0x100c');
  action('mode', { id: point.id });
  h.result(await h.next('pick'), 1);
  await until('points', u => u.instructions[0]?.mode && u.instructions[0].verified);
  action('points', { disable: [point.id] });
  await until('points', u => !u.instructions[0].enabled);
  action('points', { enable: [point.id] });
  await until('points', u => u.instructions[0].enabled && u.instructions[0].verified);
  const sent = await requests('setInstructionBreakpoints');
  assert.deepEqual(sent[0].breakpoints, [{ instructionReference: '0x1000', offset: 12 }]);
  assert.deepEqual(sent.at(-2).breakpoints, []);
  assert.deepEqual(sent.at(-1).breakpoints, [{ instructionReference: '0x1000', offset: 12, mode: 'hardware' }]);
  action('continue');
  await until('state', u => u.reason === 'instruction breakpoint');
  const hit = await until('stack');
  assert.deepEqual([hit.byInstruction, hit.frames[0].line, hit.frames[0].instruction], [true, 2, '0x100c']);

  // The same place with another reference is the same breakpoint.
  action('toggleInstruction', { reference: '0x100c', offset: 0, address: '0x100c' });
  await until('points', u => !u.instructions.length);
  action('next', { granularity: 'instruction' });
  const step = await until('stack');
  assert.deepEqual([step.byInstruction, step.frames[0].instruction], [true, '0x1010']);
  action('next');
  const line = await until('stack');
  assert.deepEqual([line.byInstruction, line.frames[0].line], [false, 3]);
  assert.deepEqual(await requests('next'), [{ threadId: 1, granularity: 'instruction' }, { threadId: 1 }]);
  await stop();
  await h.stop();
});

test('memory can be read and written, and values change with it', async t => {
  const { h, action, until, start, stop, requests, seen } = await setup(t);
  await start();
  const { items } = await until('variables', u => u.parent === 1);
  assert.deepEqual(items.map(item => item.memory), ['0x2000']);
  const { memory, writes } = seen.find(update => update.kind === 'frameSupport');
  assert.deepEqual([memory, writes], [true, true]);
  const read = async (reference, offset, count) => {
    action('readMemory', { id: 7, reference, offset, count });
    return until('memory');
  };
  assert.deepEqual(await read('0x2020', 0, 5), { kind: 'memory', id: 7, reference: '0x2020', offset: 0,
    address: '0x2020', data: Buffer.from('Hello').toString('base64'), unreadable: 0 });
  assert.equal((await read('0x2000', 0x3f0, 32)).unreadable, 16);
  assert.deepEqual(await read('0x2000', -16, 16), { kind: 'memory', id: 7, reference: '0x2000', offset: -16,
    address: '0x1ff0', data: '', unreadable: 16 });
  action('writeMemory', { reference: '0x2000', offset: 0, data: 'KgAAAA==' });
  assert.deepEqual(await until('memoryChanged'), { kind: 'memoryChanged', reference: '0x2000', offset: 0, count: 4 });
  const stack = await until('stack');
  assert.deepEqual([stack.quiet, stack.stopped], [true, false]);
  assert.equal((await until('variables', u => u.parent === 1)).items[0].value, '42');
  assert.deepEqual((await requests('writeMemory'))[0], { memoryReference: '0x2000', offset: 0, data: 'KgAAAA==' });
  // The debugger tells about changes of its own.
  action('setValue', { context: stack.context, parent: 1, name: 'a', value: '7' });
  assert.deepEqual(await until('memoryChanged'), { kind: 'memoryChanged', reference: '0x2000', offset: 0, count: 4 });
  await stop();
  await h.stop();
});
