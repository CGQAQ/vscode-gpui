import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

const prefix = 'workbench.action.speech.';
const point = character => ({ line: 0, character });

async function fixture(t, settings) {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify({ 'accessibility.voice.speechLanguage': 'fr-FR', ...settings }));
  const h = await launch(t, p, 'test/speech-fixture');
  const doc = { type: 'document', path: p.path, text: 'A🌈private-text!', languageId: 'javascript',
    active: true, version: 1, anchor: point(15), activePosition: point(1) };
  h.send(doc);
  const send = (op, value) => h.send({ type: 'command', id: 'test.speech', args: [op, value] });
  const control = async (op, value) => {
    send(op, value);
    assert.equal(await h.message(), 'done');
  };
  const run = name => h.send({ type: 'command', id: prefix + name, args: ['ignored', true] });
  const begin = async (name, approved = true) => {
    run(name);
    const prompt = await h.next('modalMessage');
    assert.match(prompt.text, /local\.speech/);
    assert.match(prompt.detail, /Provider local\.speech/);
    assert.doesNotMatch(prompt.detail, /private-text/);
    assert.ok(prompt.buttons[0].isCloseAffordance);
    if (approved) h.result(prompt, prompt.buttons.find(b => b.label === 'Allow Once').handle);
    return prompt;
  };
  const progress = async done => {
    for (;;) {
      const state = await h.next('progress');
      if (state.done === done) return state;
    }
  };
  const calls = async () => { send('calls'); return h.message(); };
  const stop = async () => assert.doesNotMatch(await h.stop(), /private-text|private-provider|voice sample/);
  return { h, doc, begin, run, send, control, progress, calls, stop };
}

test('lazy speech activation reads exactly the selected UTF-16 text once after approval', async t => {
  const { h, begin, progress, calls, control, stop } = await fixture(t);
  assert.ok(h.ready.builtinCommands.some(c => c.id === prefix + 'readSelection'));
  const menus = await h.next('menus');
  assert.equal(menus.palette[prefix + 'startDictation'], 0xffffffff);
  assert.equal(menus.palette[prefix + 'finishDictation'], 0);
  const denied = await begin('readSelection', false);
  h.result(denied, 0);
  await control('request');
  assert.deepEqual(await calls(), []);
  assert.ok(!h.pendingTypes().includes('modalMessage'));
  const prompt = await begin('readSelection');
  assert.match(prompt.detail, /14 characters in fr-FR/);
  const start = await progress(false);
  assert.ok(start.cancellable);
  assert.equal((await progress(true)).id, start.id);
  assert.deepEqual(await calls(), [['read', 'fr-FR'], ['synthesize', '🌈private-text'], ['cancel', 'read']]);
  await stop();
});

test('only finalized speech is offered for review, then applied as one checked editor edit', async t => {
  const { h, doc, begin, calls, stop } = await fixture(t);
  const prompt = await begin('startDictation');
  assert.match(prompt.detail, /microphone audio/);
  const review = await h.next('modalMessage');
  assert.deepEqual([review.detail, review.buttons[1].label], ['voice sample 🌈', 'Replace Selection']);
  assert.deepEqual(await calls(), [['dictate', 'fr-FR'], ['cancel', 'dictate']]);
  h.result(review, 1);
  const edit = await h.next('edit');
  assert.equal(edit.text, 'Avoice sample 🌈!');
  assert.equal(edit.path, doc.path);
  assert.equal(edit.version, doc.version);
  assert.deepEqual(edit.selection, { before: [point(15), point(1)], after: [point(16), point(16)] });
  h.send({ ...doc, text: edit.text, version: 2, dirty: true, anchor: point(16), activePosition: point(16) });
  h.result(edit);
  await stop();
});

test('manual finish releases listening before review and a changed caret invalidates the reply', async t => {
  const { h, doc, begin, run, calls, control, stop } = await fixture(t);
  await control('mode', 'manual');
  h.send({ ...doc, anchor: point(1) });
  await begin('startDictation');
  assert.equal(await h.message(), 'ready');
  await control('emit', { status: 2, text: 'do not insert' });
  await control('emit', { status: 3, text: 'private-text' });
  run('finishDictation');
  const review = await h.next('modalMessage');
  assert.equal(review.detail, 'private-text');
  assert.equal(review.buttons[1].label, 'Insert');
  h.send({ type: 'selection', path: doc.path, version: 1, anchor: point(0), activePosition: point(0) });
  h.result(review, 1);
  assert.deepEqual((await calls()).at(-1), ['cancel', 'dictate']);
  assert.ok(!h.pendingTypes().includes('edit'));
  await stop();
});

test('dictation ends by itself after a pause that a setting names', async t => {
  const { h, begin, control, stop } = await fixture(t, { 'accessibility.voice.speechTimeout': 700 });
  await control('mode', 'manual');
  assert.match((await begin('startDictation')).detail, /ends 0\.7 seconds after you stop speaking/);
  assert.equal(await h.message(), 'ready');
  await control('emit', { status: 3, text: 'one' });
  // Someone who goes on speaking has all the time.
  await control('emit', { status: 2, text: 'two' });
  await new Promise(resolve => setTimeout(resolve, 1200));
  assert.ok(!h.pendingTypes().includes('modalMessage'));
  await control('emit', { status: 3, text: 'two' });
  const review = await h.next('modalMessage');
  assert.equal(review.detail, 'one two');
  h.result(review, 0);
  await stop();
});

test('code between lines of backticks is not read if the setting says so', async t => {
  const { h, doc, begin, run, progress, calls, stop } = await fixture(t, { 'accessibility.voice.ignoreCodeBlocks': true });
  const select = text => {
    const lines = text.split('\n');
    const end = { line: lines.length - 1, character: lines.at(-1).length };
    h.send(Object.assign(doc, { text, version: doc.version + 1, anchor: point(0), activePosition: end }));
  };
  select('Before.\n```js\nlet a;\n```\nAfter.');
  assert.match((await begin('readSelection')).detail, /selected 14 characters/);
  await progress(true);
  select('```\nlet b;\n```');
  run('readSelection');
  assert.match((await h.next('message')).text, /only code in the selection/);
  assert.deepEqual((await calls()).find(([kind]) => kind === 'synthesize'), ['synthesize', 'Before.\nAfter.']);
  await stop();
});

test('one-shot keyword recognition never runs a command, live availability sends no offer', async t => {
  const { h, begin, calls, stop } = await fixture(t);
  await begin('recognizeKeyword');
  const result = await h.next('modalMessage');
  assert.deepEqual([result.text, result.detail], ['Keyword recognized', 'example']);
  h.result(result, 0);
  await begin('checkVoiceLive');
  assert.match((await h.next('message')).text, /Live voice is available from local.speech/);
  assert.deepEqual(await calls(), [['keyword', null], ['cancel', 'keyword'], ['voice', true]]);
  await stop();
});

test('progress cancellation, focus loss, provider disposal and a pending creation stop sessions', async t => {
  for (const [kind, mode, cancel] of [
    ['readSelection', 'wait', 'command'], ['startDictation', 'creating', 'progress'],
    ['startDictation', 'wait', 'dispose'], ['recognizeKeyword', 'wait', 'blur'], ['checkVoiceLive', 'wait', 'progress'],
  ]) {
    await t.test(kind + ' ' + cancel, async t => {
      const { h, begin, run, control, send, progress, stop } = await fixture(t);
      await control('mode', mode);
      await begin(kind);
      const state = await progress(false);
      assert.equal(await h.message(), mode === 'creating' ? 'creating' : 'ready');
      if (cancel === 'progress') h.send({ type: 'cancelProgress', id: state.id });
      if (cancel === 'command') run('cancel');
      if (cancel === 'blur') h.send({ type: 'windowState', focused: false });
      if (cancel === 'dispose') send('dispose');
      assert.equal((await progress(true)).id, state.id);
      const replies = [await h.message()];
      if (cancel === 'dispose') replies.push(await h.message());
      assert.ok(replies.includes('cancelled'));
      assert.ok(!h.pendingTypes().includes('modalMessage'));
      await stop();
    });
  }
});

test('a replacement cannot inherit an earlier request and failures disclose no text', async t => {
  const { h, begin, calls, control, stop } = await fixture(t);
  const stale = await begin('readSelection', false);
  await control('replace');
  h.result(stale, 1);
  assert.deepEqual(await calls(), []);
  for (const [mode, kind] of [['throw', 'readSelection'], ['error', 'readSelection'], ['missing', 'startDictation']]) {
    await control('mode', mode);
    assert.match((await begin(kind)).detail, /replacement/);
    assert.equal((await h.next('message')).text, 'The speech provider could not complete this request.');
  }
  assert.equal((await calls()).filter(([action]) => action === 'cancel').length, 3);
  await stop();
});

test('multiple providers require an explicit choice and a disposed picker row cannot acquire consent', async t => {
  const { h, run, control, calls, stop } = await fixture(t);
  await control('second');
  run('readSelection');
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(x => [x.label, x.description]), [['sample', 'local.speech'], ['second', 'local.speech']]);
  await control('replace');
  h.result(pick, 1);
  assert.deepEqual(await calls(), []);
  assert.ok(!h.pendingTypes().includes('modalMessage'));
  run('readSelection');
  const current = await h.next('pick');
  h.result(current, current.items.find(i => i.label === 'replacement').handle);
  const prompt = await h.next('modalMessage');
  assert.match(prompt.detail, /local\.speech \(replacement\)/);
  h.result(prompt, 0);
  assert.deepEqual(await calls(), []);
  await stop();
});

test('background listening, declined transcripts and unsafe recognized content cause no edits', async t => {
  const { h, begin, control, calls, stop } = await fixture(t);
  h.send({ type: 'windowState', focused: false });
  await begin('recognizeKeyword');
  assert.match((await h.next('message')).text, /Focus this window/);
  assert.deepEqual(await calls(), []);
  h.send({ type: 'windowState', focused: true });
  await begin('startDictation');
  h.result(await h.next('modalMessage'), 0);
  await control('mode', 'manual');
  await begin('startDictation');
  assert.equal(await h.message(), 'ready');
  await control('emit', { status: 3, text: 'not\0text' });
  assert.match((await h.next('message')).text, /could not complete/);
  assert.equal((await calls()).filter(([kind]) => kind === 'cancel').length, 2);
  assert.ok(!h.pendingTypes().some(type => type === 'edit' || type === 'modalMessage'));
  await stop();
});
