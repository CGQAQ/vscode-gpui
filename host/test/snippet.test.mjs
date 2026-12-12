import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

const pos = (line, character) => ({ line, character });
const stop = (index, start, end = start) => ({ index, start, end });

async function setup(t, text = '', position = pos(0, 0), anchor = position, name = 'snippets.js', ...extra) {
  const p = project(t);
  const h = await launch(t, p, resolve('test/snippet-fixture'), ...extra);
  const path = resolve(p.root, name);
  h.send({ type: 'document', path, text, version: 1, active: true, languageId: 'javascript',
    activePosition: position, anchor, dirty: false });
  return {
    h,
    async complete(label) {
      h.send({ type: 'complete', path, version: 1, anchor, position, session: 1 });
      const { items } = await h.next('completions');
      assert.deepEqual(items.map(item => item.label), [label]);
      h.send({ type: 'acceptCompletion', session: 1, index: 0 });
      return h.next('completionEdit');
    },
    async insert(template, positions) {
      h.send({ type: 'command', id: 'test.insertTemplate', args: [template, positions] });
      return h.next('edit');
    },
  };
}

test('TextEditor.insertSnippet emits linked occurrences, the second placeholder and the final tabstop', async t => {
  const { h } = await setup(t);
  h.command('test.insertPair');
  const edit = await h.next('edit');
  assert.equal(edit.text, 'const key = { key: value };');
  assert.deepEqual(edit.tabstops, [stop(1, 6, 9), stop(1, 14, 17), stop(2, 19, 24), stop(0, 27)]);
  h.result(edit);
  await h.stop();
});

test('Completion preserves an explicit final position before the closing parenthesis', async t => {
  const { h, complete } = await setup(t, 'pai', pos(0, 3));
  const edit = await complete('pair');
  assert.equal(edit.text, 'pair(left, right)');
  assert.deepEqual(edit.tabstops, [stop(1, 5, 9), stop(2, 11, 16), stop(0, 16)]);
  h.result(edit);
  await h.stop();
});

test('A lazy import shifts a completion tabstop in LF coordinates while the document stays CRLF', async t => {
  const { h, complete } = await setup(t, '// 🐈\r\nans\r\ntail', pos(1, 3), pos(1, 3), 'other.js',
    resolve('test/completion-fixture'));
  const edit = await complete('answer');
  const prefix = 'import { answer } from "./answer";\n// 🐈\nanswer()';
  assert.equal(edit.text, prefix.replaceAll('\n', '\r\n') + '\r\ntail');
  assert.deepEqual(edit.tabstops, [stop(0, prefix.length)]);
  h.result(edit, undefined, false);
  await h.stop();
});

test('Linked choices and implicit final positions use absolute LF and UTF-16 offsets', async t => {
  const { h, insert } = await setup(t, 'x\r\n🐈', pos(1, 2));
  const edit = await insert('${1|red,blue|}\r\n$1:${2:🐈}');
  assert.equal(edit.text, 'x\r\n🐈red\r\nred:🐈');
  assert.deepEqual(edit.tabstops, [stop(1, 4, 7), stop(1, 8, 11), stop(2, 12, 14), stop(0, 14)]);
  h.result(edit);
  assert.equal(await h.message(), true);
  await h.stop();
});

test('An unchanged selection still starts a snippet and propagates a rejected native edit', async t => {
  const { h, insert } = await setup(t, 'x\r\ntag', pos(1, 3), pos(1, 0));
  const edit = await insert('${1:tag}');
  assert.equal(edit.text, 'x\r\ntag');
  assert.deepEqual(edit.tabstops, [stop(1, 2, 5), stop(0, 5)]);
  h.result(edit, undefined, false);
  assert.equal(await h.message(), false);
  await h.stop();
});

test('Complex snippets and multiple ranges fall back to plain rendered edits', async t => {
  const { h, insert } = await setup(t, 'ab');
  for (const [template, expected, positions] of [
    ['${1:${2:inner}}', 'innerab'],
    ['${1:abc} ${1/(.+)/$1/}', 'abc abcab'],
    ['x' + '$1'.repeat(512), 'xab'],
    ['${1:x}', 'xabx', [[0, 0], [0, 2]]],
  ]) {
    const edit = await insert(template, positions);
    assert.equal(edit.text, expected);
    assert.equal(edit.tabstops, undefined);
    h.result(edit, undefined, false);
    assert.equal(await h.message(), false);
  }
  await h.stop();
});

test('TextEditor.insertSnippet resolves selection variables per range and keeps literal dollar signs', async t => {
  const { h, insert } = await setup(t, '🧪 $1', pos(0, 5), pos(0, 0));
  const edit = await insert('($TM_SELECTED_TEXT) $TM_FILENAME');
  assert.equal(edit.text, '(🧪 $1) snippets.js');
  h.result(edit);
  assert.equal(await h.message(), true);
  await h.stop();
});

test('a direct snippet cannot split an emoji or insert outside the file', async t => {
  const { h } = await setup(t, '😀');
  for (const where of [[0, 1], [0, 3], [1, 0]]) {
    h.send({ type: 'command', id: 'test.insertTemplate', args: ['new', [where]] });
    assert.match(await h.message(), /Invalid UTF-16 edit position/);
  }
  await h.stop();
});
