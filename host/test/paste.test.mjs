import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const pos = character => ({ line: 0, character });
async function setup(t, secondary) {
  const p = project(t);
  const h = await launch(t, p, resolve('test/paste-fixture'));
  const event = { type: 'document', path: p.path, text: '😀 old tail\r\n', version: 1,
    active: true, languageId: 'javascript', anchor: pos(6), activePosition: pos(3), dirty: false, secondary };
  h.send(event);
  return { h, event, async paste(value, args, id = 'editor.action.pasteAs') {
    h.send({ type: 'command', id, args: [args] });
    const read = await h.next('clipboard');
    assert.equal(read.operation, 'read');
    h.result(read, value, value !== undefined);
  } };
}

test('Paste As ranks providers by yieldTo, resolves the choice and commits its snippet with the additional edit', async t => {
  const { h, paste } = await setup(t);
  await paste('name');
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(i => i.label), ['Insert linked pair', 'List ranges', 'Insert Plain Text']);
  h.result(pick, 0);
  const edit = await h.next('edit');
  assert.equal(edit.text, '// imported\r\n😀 name = name; tail\r\n');
  assert.deepEqual(edit.tabstops.map(s => [s.index, s.start, s.end]), [[1, 15, 19], [1, 22, 26], [0, 27, 27]]);
  assert.deepEqual(edit.selection.before, [pos(6), pos(3)]);
  h.result(edit);
  await h.stop();
});

test('a targeted paste receives normalized UTF-16 ranges and applies to every selection', async t => {
  const { h, paste } = await setup(t, [[pos(7), pos(11)]]);
  await paste('data', { kind: 'text.pair.ranges' });
  const edit = await h.next('edit');
  const body = '["text.pair.ranges","old","tail"]';
  assert.equal(edit.text, '😀 ' + body + ' ' + body + '\r\n');
  h.result(edit);
  await h.stop();
});

test('declined clipboard requests and cancelled choices leave literal text and subsequent pastes intact', async t => {
  const { h, paste } = await setup(t);
  await paste(undefined);
  await paste('cancel');
  h.result(await h.next('pick'), undefined, false);
  const raw = 'a$1\\}b';
  await paste(raw, undefined, 'editor.action.pasteAsText');
  const edit = await h.next('edit');
  assert.equal(edit.text, '😀 ' + raw + ' tail\r\n');
  assert.deepEqual(edit.tabstops.map(s => s.index), [0]);
  h.result(edit);
  await paste('text', { preferences: ['missing', 'text.plain', 'text.pair'] });
  const preferred = await h.next('edit');
  assert.equal(preferred.text, '😀 text tail\r\n');
  h.result(preferred);
  await h.stop();
});

test('moving the caret cancels a pending provider and dismisses a stale picker, disposal removes actions', async t => {
  const { h, event, paste } = await setup(t);
  await paste('wait');
  assert.equal(await h.message(), 'waiting');
  h.send({ ...event, activePosition: pos(0) });
  assert.equal(await h.message(), 'cancelled');
  await paste('pick');
  const pick = await h.next('pick');
  h.send(event);
  assert.equal((await h.next('dismissPick')).requestId, pick.requestId);
  h.result(pick, 0);
  h.command('test.disposePaste');
  await paste('disposed', { kind: 'text.pair' });
  assert.match((await h.next('message')).text, /No matching paste/);
  await h.stop();
});

test('automatic paste advertises only matching files, uses kind preferences and bypasses the picker', async t => {
  const { h, event } = await setup(t);
  const support = await h.next('pasteSupport');
  assert.equal(support.path, event.path);
  assert.equal(support.languageId, 'javascript');
  for (const [text, preferences, expected] of [
    ['test', [], 'automatic test'],
    ['test', ['missing', 'text.pair.ranges'], 'second test'],
    ['test', ['text.plain'], 'test'],
    ['plain', [], 'plain'],
    ['stalled', [], 'stalled'],
  ]) {
    h.send({ ...event, type: 'automaticPaste', text, preferences });
    const edit = await h.next('edit');
    assert.equal(edit.text, '😀 ' + expected + ' tail\r\n');
    h.result(edit);
  }
  h.command('test.disposePaste');
  assert.equal((await h.next('pasteSupport')).path, undefined);
  await h.stop();
});

test('automatic paste rejects stale gestures and cancels on caret movement', async t => {
  const { h, event } = await setup(t);
  await h.next('pasteSupport');
  const gesture = { ...event, type: 'automaticPaste', text: 'bad' };
  h.send({ ...gesture, version: 0 });
  h.send({ ...gesture, anchor: pos(0) });
  h.send({ ...gesture, text: 'wait' });
  assert.equal(await h.message(), 'waiting');
  h.send({ ...event, anchor: pos(0) });
  assert.equal(await h.message(), 'cancelled');
  h.send({ ...gesture, anchor: pos(0), text: 'ok' });
  const edit = await h.next('edit');
  assert.equal(edit.text, 'automatic okold tail\r\n');
  h.result(edit);
  await h.stop();
});
