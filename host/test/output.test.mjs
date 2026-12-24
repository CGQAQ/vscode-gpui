import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

async function setup(t, logger = false, levels, asked) {
  const p = project(t);
  p.env = { CODE_GPUI_LOGS_DIR: join(p.dir, 'logs') };
  if (asked) p.env.CODE_GPUI_LOG_LEVELS = JSON.stringify(asked);
  if (levels) {
    mkdirSync(join(p.dir, 'state'));
    writeFileSync(join(p.dir, 'state', 'log-levels.json'), JSON.stringify(levels));
  }
  if (logger) {
    p.preload = './test/proxy-probe.mjs';
    p.env.CODE_GPUI_TEST_PROXY = 'MainThreadLogger';
  }
  const h = await launch(t, p, resolve('test/output-fixture'));
  const invoke = (index, ...calls) => h.send({ type: 'command', id: 'test.output', args: [index, calls] });
  const event = () => h.next('outputChannel');
  const append = () => h.next('channelAppend');
  invoke(0);
  const registered = [];
  for (let i = 0; i < 3; i++) registered[i] = await event();
  assert.ok(registered.every(item => item.op === 'register' && item.extension === 'test.output'));
  const [build, tools, diagnostics] = ['Build', 'Tools', 'Diagnostics'].map(label => registered.find(item => item.label === label));
  return { p, h, invoke, event, append, build, tools, diagnostics };
}

test('registered loggers retain offsets and history across visibility changes and duplicate registration', async t => {
  const { h, invoke, event, append } = await setup(t, true);
  const a = 'mem://first/output.log';
  const b = 'mem://second/output.log';
  const attrs = { id: 'a', name: 'Test Log', extensionId: 'test.output', hidden: true, logLevel: 2 };
  invoke('logger',
    ['register', a, attrs], ['register', b, { id: 'b', logLevel: 0 }],
    ['log', a, [[1, 'ignored'], [2, '中']]], ['flush', a], ['flush', a],
    ['log', b, [[5, 'off']]], ['visible', a, true], ['visible', a, true],
    ['register', a, attrs], ['log', a, [[3, '🙂']]], ['flush', a],
    ['dispose', b], ['dispose', b], ['visible', b, true], ['dispose', a]);
  assert.equal(await h.message(), 'delivered');
  assert.deepEqual(await event(), { type: 'outputChannel', op: 'register', id: 'a', label: 'Test Log',
    extension: 'test.output', language: 'log', level: 2, hidden: true });
  const second = await event();
  assert.deepEqual([second.id, second.label, second.level], ['b', 'b', 0]);
  for (const visible of [true, false]) {
    assert.deepEqual(await event(), { type: 'outputChannel', op: 'visibility', id: 'a', visible });
  }
  const first = await append();
  assert.match(first.text, /\[debug\] 中\n$/);
  assert.equal(first.offset, 0);
  const next = await append();
  assert.match(next.text, /\[info\] 🙂\n$/);
  assert.equal(next.offset, 3);
  for (const id of ['b', 'a']) assert.deepEqual(await event(), { type: 'outputChannel', op: 'dispose', id });
  assert.ok(!h.pendingTypes().some(type => ['outputChannel', 'channelAppend'].includes(type)));
  await h.stop();
});

test('output channel offsets cover raw UTF-8 fragments, replace, clear, reveal and hide', async t => {
  const { h, invoke, event, append, build, tools } = await setup(t);
  assert.equal(build.language, 'javascript');
  assert.equal(build.id, 'extension-output-test.output-#1-Build');
  assert.equal(tools.id, 'extension-output-test.output-#2-Tools');
  invoke(0, ['append', '中🙂'], ['appendLine', 'suffix'], ['show', true]);
  assert.deepEqual(await append(), { type:'channelAppend', id: build.id, offset:0, text:'中🙂' });
  assert.deepEqual(await append(), { type:'channelAppend', id: build.id, offset:7, text:'suffix\n' });
  assert.deepEqual(await event(), { type:'outputChannel', op:'show', id: build.id, preserveFocus:true });
  h.send({ type: 'visibleOutput', id: build.id });
  invoke(1, ['appendLine', 'other'], ['hide']);
  assert.equal((await append()).id, tools.id);
  assert.deepEqual(await event(), { type:'outputChannel', op:'hide', id: tools.id });
  invoke(0, ['replace', 'π'], ['clear'], ['append', 'kept'], ['hide']);
  assert.equal((await append()).offset, 14);
  assert.equal((await event()).till, 14);
  assert.equal((await event()).till, 16);
  assert.deepEqual(await append(), { type:'channelAppend', id: build.id, offset:16, text:'kept' });
  assert.equal((await event()).op, 'hide');
  invoke(0, ['dispose']);
  assert.deepEqual(await event(), { type:'outputChannel', op:'dispose', id: build.id });
  await h.stop();
});

test('log channels use their upstream id and honor per-channel log level changes', async t => {
  const { h, invoke, event, append, diagnostics: { id, level } } = await setup(t);
  assert.equal(level, 3);
  invoke(2, ['debug', 'skip'], ['warn', 'check'], ['show']);
  assert.match((await append()).text, /\[warning\] check\n$/);
  assert.deepEqual(await event(), { type:'outputChannel', op:'show', id, preserveFocus:false });
  h.send({ type: 'outputLevel', id, level: 1 });
  assert.deepEqual(await event(), { type:'outputChannel', op:'level', id, level:1 });
  invoke(2, ['level'], ['trace', 'visible']);
  assert.match((await append()).text, /\[info\] level 1/);
  assert.match((await append()).text, /\[trace\] visible/);
  invoke(2, ['dispose']);
  assert.deepEqual(await event(), { type:'outputChannel', op:'dispose', id });
  await h.stop();
});

test('logs start with the levels of the profile and are written in the time of the computer', async t => {
  const levels = { default: 'error', extensions: { 'Test.Output': 'debug', 'other.one': 'loud' } };
  const { p, h, invoke, append, diagnostics } = await setup(t, false, levels);
  assert.equal(diagnostics.level, 2);
  invoke(2, ['trace', 'skip'], ['debug', 'kept']);
  const { text } = await append();
  const [, day, time] = text.match(/^(\d{4}-\d\d-\d\d) (\d\d:\d\d:\d\d\.\d{3}) \[debug\] kept\n$/);
  assert.ok(Math.abs(new Date(day + 'T' + time) - Date.now()) < 60_000);
  invoke('folder');
  assert.equal(await h.message(), join(p.dir, 'logs', 'test.output'));
  await h.stop();
});

test('a level for all logs leaves the ones alone that have their own', async t => {
  const { h, invoke, event, append, diagnostics: { id, level } } = await setup(t, false, { default: 'warning' });
  assert.equal(level, 4);
  h.send({ type: 'outputLevel', level: 2 });
  assert.deepEqual(await event(), { type: 'outputChannel', op: 'level', id, level: 2 });
  invoke(2, ['level']);
  assert.match((await append()).text, /\[info\] level 2\n$/);
  h.send({ type: 'outputLevel', id, level: 1 });
  assert.equal((await event()).level, 1);
  h.send({ type: 'outputLevel', level: 9 });
  h.send({ type: 'outputLevel', level: 5 });
  invoke(2, ['level']);
  assert.match((await append()).text, /\[info\] level 1\n$/);
  // The level of all others is no own level.
  h.send({ type: 'outputLevel', id, level: 5 });
  assert.equal((await event()).level, 5);
  h.send({ type: 'outputLevel', level: 3 });
  assert.equal((await event()).level, 3);
  assert.ok(!h.pendingTypes().includes('outputChannel'));
  await h.stop();
});

test('the levels of the command line count more than the saved ones', async t => {
  const saved = { default: 'error', extensions: { 'test.output': 'debug' } };
  for (const [asked, level] of [[{ default: 'trace' }, 2], [{ extensions: { 'test.output': 'trace' } }, 1]]) {
    const { h, diagnostics } = await setup(t, false, saved, asked);
    assert.equal(diagnostics.level, level);
    await h.stop();
  }
  const { h, diagnostics } = await setup(t, false, undefined, { default: 'warning' });
  assert.equal(diagnostics.level, 4);
  await h.stop();
});

test('extensions can run native Output commands', async t => {
  const { h, event } = await setup(t);
  for (const [id, op] of [['workbench.action.showOutputChannels','pick'],['workbench.output.action.clearOutput','clearActive'],['workbench.action.output.toggleOutput','toggle']]) {
    h.command(id);
    assert.equal((await event()).op, op);
  }
  await h.stop();
});
