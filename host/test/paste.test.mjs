import assert from 'node:assert/strict';
import { dirname, join, resolve } from 'node:path';
import { writeFileSync } from 'node:fs';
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
    assert.equal(read.operation, id === 'editor.action.pasteAsText' ? 'read' : 'paste');
    h.result(read, value, value !== undefined);
  } };
}

test('Paste As ranks providers by yieldTo, resolves the choice and commits its snippet with the additional edit', async t => {
  const { h, paste } = await setup(t);
  await paste('name');
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(i => i.label), ['Insert linked pair', 'List ranges', 'Insert Plain Text', 'Configure preferred paste action...']);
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
  assert.match((await h.next('message')).text, /^No paste edits for 'text\.pair' found$/);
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
    ['test', ['text.plain']],
    ['plain', []],
  ]) {
    h.send({ ...event, type: 'automaticPaste', text, preferences });
    if (!expected) {
      // Without an edit from an extension, the editor pastes by itself.
      const paste = await h.next('defaultPaste');
      assert.deepEqual([paste.path, paste.version], [event.path, event.version]);
      continue;
    }
    const edit = await h.next('edit');
    assert.equal(edit.text, '😀 ' + expected + ' tail\r\n');
    h.result(edit);
  }
  h.command('test.disposePaste');
  const remaining = await h.next('pasteSupport');
  assert.equal(remaining.canCopy, false);
  assert.equal(remaining.plain, false);
  await h.stop();
});

test('a slow paste shows a sign, and a click on it pastes plain text at once', async t => {
  const { h, event } = await setup(t);
  await h.next('pasteSupport');
  const gesture = { ...event, type: 'automaticPaste', text: 'stalled', preferences: [], chooses: true };
  h.send(gesture);
  const sign = await h.next('transferWait');
  // The sign is where the selected text ends.
  assert.deepEqual(sign.place, { path: event.path, drop: false, position: pos(6) });
  h.send({ type: 'stopTransfer' });
  assert.deepEqual(await h.next('transferWait'), { type: 'transferWait', id: sign.id });
  const paste = await h.next('defaultPaste');
  assert.deepEqual([paste.path, paste.version, paste.choices], [event.path, event.version, false]);

  // Moving the cursor stops it, too, without a paste.
  h.send(gesture);
  const second = await h.next('transferWait');
  assert.notEqual(second.id, sign.id);
  h.send({ ...event, anchor: pos(0) });
  assert.deepEqual(await h.next('transferWait'), { type: 'transferWait', id: second.id });
  // Nothing waits any more.
  h.send({ type: 'stopTransfer' });
  h.send({ ...gesture, anchor: pos(0), text: 'plain' });
  await h.next('defaultPaste');
  await h.stop();
  assert(!h.pendingTypes().includes('transferWait'));
});

test('Paste As shows that it works, and a way that cannot be prepared is named', async t => {
  const { h, paste } = await setup(t);
  await paste('wait');
  const works = await h.next('progress');
  assert.deepEqual([works.title, works.place, works.done], ['Running paste handlers', 'window', false]);
  h.send({ type: 'stopTransfer' });
  const done = await h.next('progress');
  assert.deepEqual([done.id, done.done], [works.id, true]);
  await paste('broken');
  h.result(await h.next('pick'), 0);
  assert.match((await h.next('error')).text, /^Error resolving edit 'Insert linked pair':\nNo pair for this$/);
  await h.stop(/Error: /);
});

test('what was pasted can become another choice, and plain text again', async t => {
  const { h, event } = await setup(t);
  await h.next('pasteSupport');
  const { path } = event;
  const change = async (version, value) => {
    h.send({ type: 'changeTransfer', path, version });
    const pick = await h.next('pick');
    assert.equal(pick.placeholder, 'Select Paste Action');
    h.result(pick, value);
    return pick.items;
  };
  const undo = async version => {
    const request = await h.next('nativeCommand');
    assert.equal(request.id, 'undo');
    h.result(request);
    h.send({ ...event, version });
  };
  h.send({ ...event, type: 'automaticPaste', text: 'test', preferences: [], chooses: true });
  const first = await h.next('edit');
  assert.equal(first.text, '😀 automatic test tail\r\n');
  h.result(first);
  assert.equal((await h.next('transferChoices')).drop, false);
  h.send({ ...event, version: 2, text: first.text });

  // The same one again changes nothing.
  const items = await change(2, 0);
  assert.deepEqual(items.map(i => [i.label, i.description]), [['First action', 'current'], ['Second action', undefined],
    ['Insert Plain Text', undefined], ['Configure preferred paste action...', undefined]]);
  await change(2, 1);
  await undo(3);
  const second = await h.next('edit');
  assert.equal(second.text, '😀 second test tail\r\n');
  h.result(second);
  await h.next('transferChoices');
  h.send({ ...event, version: 4, text: second.text });

  assert.equal((await change(4, 2))[1].description, 'current');
  await undo(5);
  const plain = await h.next('defaultPaste');
  assert.deepEqual([plain.path, plain.version, plain.choices], [path, 5, true]);
  h.send({ ...event, version: 6, text: '😀 test tail\r\n' });

  await change(6, 3);
  const { id, arg } = await h.next('nativeCommand');
  assert.deepEqual([id, arg], ['workbench.action.configurePreferredPasteAction', undefined]);

  // Nothing is offered when there is only one way, or without the button.
  h.send({ ...event, type: 'automaticPaste', version: 6, text: 'plain', preferences: [], chooses: true });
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

test('prepared clipboard objects survive selection changes and only match the original clipboard entry', async t => {
  const { h, event } = await setup(t, [[pos(7), pos(11)]]);
  assert.equal((await h.next('pasteSupport')).canCopy, true);
  const copy = { ...event, type: 'prepareCopy', text: 'old\ntail', copyId: 'one' };
  h.send(copy);
  const target = { ...event, secondary: [], anchor: pos(11), activePosition: pos(7) };
  h.send(target);
  const paste = { ...target, type: 'automaticPaste', text: copy.text, copyId: copy.copyId };
  const check = async (overrides, expected) => {
    h.send({ ...paste, ...overrides });
    const edit = await h.next('edit');
    assert.equal(edit.text, '😀 old ' + expected + '\r\n');
    h.result(edit);
  };
  await check({}, 'source old/tail');
  await check({ text: 'other' }, 'automatic other');
  await check({ copyId: 'different' }, 'automatic old\r\ntail');
  h.command('editor.action.pasteAs');
  const read = await h.next('clipboard');
  h.send({ type: 'result', requestId: read.requestId, ok: true, value: copy.text, copyId: copy.copyId });
  const pick = await h.next('pick');
  assert.equal(pick.items[0].label, 'Insert prepared source');
  h.result(pick, undefined, false);
  h.send({ type: 'clearCopy' });
  await check({}, 'automatic old\r\ntail');
  await h.stop();
});

test('a newer copy cancels outstanding preparation and is usable after a cut', async t => {
  const { h, event } = await setup(t);
  await h.next('pasteSupport');
  const source = { ...event, text: 'delay here', anchor: pos(0), activePosition: pos(5), version: 2 };
  h.send(source);
  h.send({ ...source, type: 'prepareCopy', text: 'delay', copyId: 'first' });
  assert.equal(await h.message(), 'preparing');
  const next = { ...source, anchor: pos(6), activePosition: pos(10) };
  h.send(next);
  h.send({ ...next, type: 'prepareCopy', text: 'here', copyId: 'second' });
  assert.equal(await h.message(), 'copy cancelled');
  const cut = { ...next, text: 'delay ', activePosition: pos(6), version: 3 };
  h.send(cut);
  h.send({ ...cut, type: 'automaticPaste', text: 'here', copyId: 'second' });
  const edit = await h.next('edit');
  assert.equal(edit.text, 'delay source here');
  h.result(edit);
  await h.stop();
});

test('explicit Paste As supplies image bytes without inventing a file URI and honors refusal', async t => {
  const { h, paste } = await setup(t);
  const image = { mime: 'image/png', name: 'image.png', base64: 'iVBORw==' };
  await paste(undefined);
  await paste({ image }, undefined, 'editor.action.pasteAsText');
  await paste({ image });
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(i => i.label), ['Insert PNG details', 'Configure preferred paste action...']);
  h.result(pick, 0);
  const edit = await h.next('edit');
  assert.equal(edit.text, '😀 image.png / 137 / false tail\r\n');
  h.result(edit);
  await h.stop();
});

test('copied files offer lazy file bytes, URI list and workspace-relative paths', async t => {
  const { h, paste, event } = await setup(t);
  const file = join(dirname(event.path), 'a #.png');
  writeFileSync(file, Buffer.from([31, 0, 99]));
  await paste({ paths: [file] });
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(i => i.label), ['Insert PNG details', 'Insert Relative Path', 'Insert Path',
    'Configure preferred paste action...']);
  h.result(pick, 0);
  const edit = await h.next('edit');
  assert.equal(edit.text, '😀 a #.png / 31 / true tail\r\n');
  h.result(edit);
  await paste({ paths: [file] }, { kind: 'uri.path.relative' });
  const relative = await h.next('edit');
  assert.equal(relative.text, '😀 a #.png tail\r\n');
  h.result(relative);
  await h.stop();
});
