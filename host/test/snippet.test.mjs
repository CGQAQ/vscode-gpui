import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { displayPath, launch, project } from './helpers.mjs';

const pos = (line, character) => ({ line, character });
const stop = (index, start, end = start) => ({ index, start, end });

async function setup(t, text = '', position = pos(0, 0), anchor = position, name = 'snippets.js', ...extra) {
  const p = project(t);
  const h = await launch(t, p, resolve('test/snippet-fixture'), ...extra);
  const path = resolve(p.root, name);
  h.send({ type: 'document', path, text, version: 1, active: true, languageId: 'javascript',
    activePosition: position, anchor, dirty: false });
  return {
    h, root: p.root,
    async complete(label) {
      h.send({ type: 'complete', path, version: 1, anchor, position, session: 1 });
      const { items } = await h.next('completions');
      assert.deepEqual(items.map(item => item.label), [label]);
      h.send({ type: 'acceptCompletion', session: 1, id: items[0].id, version: 1, position, anchor });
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

test('Choice options reach both direct and completion edits, only on the first occurrence', async t => {
  const { h, complete } = await setup(t, 'cho', pos(0, 3), pos(0, 0));
  function check(edit) {
    assert.equal(edit.text, 'const red = "red"; // note');
    assert.deepEqual(edit.tabstops, [
      { ...stop(1, 6, 9), choices: ['red', 'green', 'blue'] },
      stop(1, 13, 16), stop(2, 22, 26), stop(0, 26),
    ]);
    h.result(edit, undefined, false);
  }
  h.command('test.insertChoice');
  check(await h.next('edit'));
  check(await complete('choice'));
  await h.stop();
});

test('Escapes and forward mirrors preserve each group’s decoded alternatives', async t => {
  const { h, insert } = await setup(t);
  const edit = await insert('$1 ${1|a\\,b,c\\|d,e\\\\f|} ${2|🐈,🧪|} $2$0');
  assert.equal(edit.text, 'a,b a,b 🐈 🐈');
  assert.deepEqual(edit.tabstops, [
    { ...stop(1, 0, 3), choices: ['a,b', 'c|d', 'e\\f'] }, stop(1, 4, 7),
    { ...stop(2, 8, 10), choices: ['🐈', '🧪'] }, stop(2, 11, 13), stop(0, 13),
  ]);
  h.result(edit);
  assert.equal(await h.message(), true);
  await h.stop();
});

test('Singleton, multiline or oversized options retain the editable first value without a choice list', async t => {
  const { h, insert } = await setup(t);
  for (const options of ['red', 'red,a\nb', 'red,' + '🧪'.repeat(257), Array(129).fill('red').join(',')]) {
    const edit = await insert('${1|' + options + '|}-$1');
    assert.equal(edit.text, 'red-red');
    assert.deepEqual(edit.tabstops, [stop(1, 0, 3), stop(1, 4, 7), stop(0, 7)]);
    h.result(edit, undefined, false);
    assert.equal(await h.message(), false);
  }
  const groups = Array.from({ length: 65 }, (_, i) => '${' + (i + 1) + '|x,' + 'y'.repeat(1023) + '|}');
  const edit = await insert(groups.join(' '));
  assert.equal(edit.tabstops.filter(s => s.choices).length, 64);
  assert.deepEqual(edit.tabstops.at(-2), stop(65, 128, 129));
  h.result(edit);
  assert.equal(await h.message(), true);
  await h.stop();
});

test('A lazy import shifts a completion tabstop in LF coordinates while the document stays CRLF', async t => {
  const { h, complete } = await setup(t, '// 🐈\r\nans\r\ntail', pos(1, 3), pos(1, 3), 'other.js',
    resolve('test/completion-fixture'));
  const edit = await complete('answer');
  const prefix = 'import { answer } from "./answer";\n// 🐈\nanswer()';
  assert.equal(edit.text, prefix.replaceAll('\n', '\r\n') + '\r\ntail');
  assert.deepEqual(edit.tabstops, [{ ...stop(0, prefix.length), alone: true }]);
  h.result(edit, undefined, false);
  await h.stop();
});

test('Linked choices and implicit final positions use absolute LF and UTF-16 offsets', async t => {
  const { h, insert } = await setup(t, 'x\r\n🐈', pos(1, 2));
  const edit = await insert('${1|red,blue|}\r\n$1:${2:🐈}');
  assert.equal(edit.text, 'x\r\n🐈red\r\nred:🐈');
  assert.deepEqual(edit.tabstops, [
    { ...stop(1, 4, 7), choices: ['red', 'blue'] }, stop(1, 8, 11), stop(2, 12, 14), stop(0, 14),
  ]);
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

test('Fields can be inside of others and in several ranges', async t => {
  const { h, insert } = await setup(t, 'ab');
  const inside = stop => ({ ...stop, depth: 1 }), second = stop => ({ ...stop, cursor: 1 });
  for (const [template, expected, stops, positions] of [
    ['${1:${2:inner}}', 'innerab', [stop(1, 0, 5), inside(stop(2, 0, 5)), stop(0, 5)]],
    // The first text counts for all places of a field, with the fields inside of it.
    ['${1:a${2:b}} $1 ${1:c}', 'ab ab abab',
      [stop(1, 0, 2), inside(stop(2, 1, 2)), stop(1, 3, 5), inside(stop(2, 4, 5)), stop(1, 6, 8), inside(stop(2, 7, 8)), stop(0, 8)]],
    ['($0)$0', '()ab', [stop(0, 1), stop(0, 2)]],
    ['${1:x}', 'xabx', [stop(1, 0, 1), stop(0, 1), second(stop(1, 3, 4)), second(stop(0, 4))], [[0, 0], [0, 2]]],
    ['x' + '$1'.repeat(512), 'xab'],
  ]) {
    const edit = await insert(template, positions);
    assert.equal(edit.text, expected);
    assert.deepEqual(edit.tabstops, stops);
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

test('a snippet does not split an emoji, and a place after the text is its end', async t => {
  const { h, insert } = await setup(t, '😀');
  for (const [where, expected] of [[[0, 1], 'new😀'], [[0, 3], '😀new'], [[1, 0], '😀new']]) {
    const edit = await insert('new', [where]);
    assert.equal(edit.text, expected);
    h.result(edit, undefined, false);
    assert.equal(await h.message(), false);
  }
  await h.stop();
});

test('workspace snippet fields span edits, preserving literal gaps, CRLF and a closed file snapshot', async t => {
  const { h, root } = await setup(t, 'left 😀 right\r\n  tail');
  const path = resolve(root, 'partner.js');
  writeFileSync(path, 'base');
  h.command('test.workspaceTemplate');
  const request = await h.next('workspaceEdit');
  const [active, closed] = request.changes;
  assert.equal(active.text, '// $1\r\nkey 😀 key value\r\n  tail');
  assert.deepEqual(active.tabstops, [stop(1, 6, 9), stop(1, 13, 16), stop(2, 17, 22), stop(0, 22)]);
  assert.deepEqual(closed, { path, original: 'base', text: 'done (base) partner.js' });
  h.result(request, null, false);
  assert.deepEqual(await h.message(), { workspaceSnippet: false });
  await h.stop();
});

test('workspace snippets keep per-range indentation and cursor variables, with optional keepWhitespace', async t => {
  const { h } = await setup(t, 'x\n  tail');
  for (const keepWhitespace of [false, true]) {
    h.send({ type: 'command', id: 'test.workspaceTemplate', args: [{ indent: true, keepWhitespace }] });
    const op = await h.next('edit');
    const prefix = 'x\n  tail\n' + (keepWhitespace ? '' : '  ');
    assert.equal(op.text, prefix + 'next 2 0');
    assert.deepEqual(op.tabstops, [stop(1, prefix.length, prefix.length + 4), stop(0, op.text.length)]);
    h.result(op);
    assert.deepEqual(await h.message(), { workspaceSnippet: true });
  }
  await h.stop();
});

test('a snippet gets the indentation of the file, and its fields move with it', async t => {
  const text = '    run();', template = '\tif ($1) {\n\t\t$TM_SELECTED_TEXT\n  \t}$0';
  const { h, root } = await setup(t, text, pos(0, 10), pos(0, 4));
  const path = resolve(root, 'snippets.js');
  for (const [indentation, expected, first] of [
    [{ tabSize: 4, insertSpaces: true, indentSize: null }, '        if () {\n            run();\n        }', 12],
    [{ tabSize: 8, insertSpaces: true, indentSize: 2 }, '      if () {\n        run();\n        }', 10],
    [{ tabSize: 4, insertSpaces: false, indentSize: null }, '    \tif () {\n\t\t\trun();\n\t\t}', 9],
  ]) {
    h.send({ type: 'document', path, text, version: 1, active: true, languageId: 'javascript',
      activePosition: pos(0, 10), anchor: pos(0, 4), dirty: false, indentation });
    h.send({ type: 'command', id: 'test.insertTemplate', args: [template] });
    const edit = await h.next('edit');
    assert.equal(edit.text, expected);
    assert.deepEqual(edit.tabstops, [stop(1, first), stop(0, expected.length)]);
    h.result(edit, false);
  }
  await h.stop();
});

test('TextEditor snippets transform filenames, conditionals and escaped literals with linked tabstops', async t => {
  const { h, insert } = await setup(t, '', pos(0, 0), pos(0, 0), 'foo-bar.js');
  const edit = await insert('${1:${TM_FILENAME/(.*)\\.(js)$/${1:/pascalcase}${2:+File}/}} $1 ' +
    '${TM_FILENAME/(no)/${1:?yes:no}/} ${TM_FILENAME/no/unchanged/} \\${TM_SELECTED_TEXT/(/x/}$0');
  assert.equal(edit.text, 'FooBarFile FooBarFile no foo-bar.js ${TM_SELECTED_TEXT/(/x/}');
  assert.deepEqual(edit.tabstops, [stop(1, 0, 10), stop(1, 11, 21), stop(0, edit.text.length)]);
  h.result(edit);
  assert.equal(await h.message(), true);
  await h.stop();
});

test('workspace, comment, time and random variables share the document context and mirror one UUID', async t => {
  const { h, root, insert } = await setup(t);
  const edit = await insert('$WORKSPACE_NAME $WORKSPACE_FOLDER $RELATIVE_FILEPATH $LINE_COMMENT $BLOCK_COMMENT_START ' +
    '$BLOCK_COMMENT_END $CURRENT_YEAR-$CURRENT_MONTH-$CURRENT_DATE $RANDOM $RANDOM_HEX ${1:$UUID} $1$0');
  const prefix = 'project ' + displayPath(root) + ' snippets.js // /* */ ';
  assert.ok(edit.text.startsWith(prefix), edit.text);
  assert.match(edit.text.slice(prefix.length), /^\d{4}-\d\d-\d\d \d{6} [a-f0-9]{6} ([a-f0-9-]{36}) \1$/);
  h.result(edit);
  assert.equal(await h.message(), true);
  await h.stop();
});

test('each TextEditor insertion retains its cursor number and current word', async t => {
  const { h, insert } = await setup(t, 'one two');
  const edit = await insert('[$CURSOR_INDEX:$CURSOR_NUMBER:$TM_CURRENT_WORD]', [[0, 4], [0, 0]]);
  assert.equal(edit.text, '[1:2:one]one [0:1:two]two');
  h.result(edit);
  assert.equal(await h.message(), true);
  await h.stop();
});

test('workspace edits transform the replaced text before assigning linked fields', async t => {
  const { h } = await setup(t, 'x\n  tail');
  h.send({ type: 'command', id: 'test.workspaceTemplate', args: [{
    indent: true, template: '${1:${SELECTION/(.+)/${1:/upcase}/}} $1$0',
  }] });
  const op = await h.next('edit');
  assert.equal(op.text, 'x\n  TAIL TAIL');
  assert.deepEqual(op.tabstops, [stop(1, 4, 8), stop(1, 9, 13), stop(0, 13)]);
  h.result(op);
  assert.deepEqual(await h.message(), { workspaceSnippet: true });
  await h.stop();
});

test('accepted completion snippets expand transformed variables in the target document', async t => {
  const { h, complete } = await setup(t, 'var', pos(0, 3));
  const edit = await complete('variable');
  assert.equal(edit.text, 'Snippets.Snippets');
  assert.deepEqual(edit.tabstops, [stop(1, 0, 8), stop(1, 9, 17), stop(0, 17)]);
  h.result(edit);
  await h.stop();
});

test('empty global matches advance by Unicode code point and never split an emoji', async t => {
  const { h, insert } = await setup(t, '🐈', pos(0, 2), pos(0, 0));
  const edit = await insert('${SELECTION/(?=)/-/gu}');
  assert.equal(edit.text, '-🐈-');
  h.result(edit);
  assert.equal(await h.message(), true);
  await h.stop();
});

test('transform output is bounded before the edit reaches the workbench', async t => {
  const text = 'x'.repeat(65536);
  const { h } = await setup(t, text, pos(0, text.length), pos(0, 0));
  h.send({ type: 'command', id: 'test.insertTemplate', args: ['${TM_SELECTED_TEXT/(.+)/' + '$1'.repeat(257) + '/}'] });
  assert.match(await h.message(), /Expanded snippet exceeds 16 MiB/);
  await h.stop();
});

function transforms(h, edit, text, session = 1) {
  const fields = edit.tabstops.filter(stop => stop.transform).map(({ transform }) => ({ text, transform }));
  h.send({ type: 'snippetTransform', fields, session });
  return h.next('snippetTransformed');
}

test('numbered transforms leave the initial linked choice intact and use live text on exit', async t => {
  const { h, insert } = await setup(t);
  const edit = await insert('${1|foo,bar|} $1 ${1/(.*)/${1:/pascalcase}/} ${1/(foo)?(bar)?/${1:?hit:miss}/i} ${2:end}$0');
  assert.equal(edit.text, 'foo foo foo foo end');
  assert.deepEqual(edit.tabstops.map(({ transform, ...s }) => s), [
    { ...stop(1, 0, 3), choices: ['foo', 'bar'] }, stop(1, 4, 7), stop(1, 8, 11),
    stop(1, 12, 15), stop(2, 16, 19), stop(0, 19),
  ]);
  assert.deepEqual(edit.tabstops.map(s => !!s.transform), [false, false, true, true, false, false]);
  h.result(edit);
  assert.equal(await h.message(), true);
  assert.deepEqual((await transforms(h, edit, 'bar')).values, ['Bar', 'miss']);
  assert.deepEqual((await transforms(h, edit, 'FOO')).values, ['FOO', 'hit']);
  await h.stop();
});

test('forward transformed mirrors preserve escaped delimiters, Unicode, flags, indentation and literals', async t => {
  const { h, insert } = await setup(t, '  ', pos(0, 2));
  const edit = await insert('${1/^(.+)/${1:/upcase}\\/x/gmu} ${1:seed} ${1/(?=)/-/gu} $0');
  assert.equal(edit.text, '  seed seed seed ');
  h.result(edit);
  assert.equal(await h.message(), true);
  assert.deepEqual(await transforms(h, edit, '🐈\na$1', 72), {
    type: 'snippetTransformed', session: 72, values: ['🐈/x\n  A$1/x', '-🐈-\n  -a-$-1-'],
  });
  await h.stop();
});

test('workspace snippet edits preserve placeholder transforms and apply conditional fallbacks', async t => {
  const { h } = await setup(t, 'x\n  tail');
  h.send({ type: 'command', id: 'test.workspaceTemplate', args: [{
    indent: true, template: '${1:$TM_SELECTED_TEXT}:${1/(missing)/${1:-fallback}/}$0',
  }] });
  const edit = await h.next('edit');
  assert.equal(edit.text, 'x\n  tail:tail');
  h.result(edit);
  assert.deepEqual(await h.message(), { workspaceSnippet: true });
  assert.deepEqual((await transforms(h, edit, 'tail')).values, ['fallback']);
  await h.stop();
});

test('a pathological placeholder times out atomically and the next request still completes', async t => {
  const { h, insert } = await setup(t);
  const edit = await insert('${1:x} ${1/./ok/} ${1/^(a+)+$/yes/}$0');
  h.result(edit);
  assert.equal(await h.message(), true);
  const result = await transforms(h, edit, 'a'.repeat(4096) + '!');
  assert.match(result.error, /placeholder transform timed out/);
  assert.equal(result.values, undefined);
  assert.deepEqual((await transforms(h, edit, 'a', 2)).values, ['ok', 'yes']);
  await h.stop();
});

test('invalid or oversized placeholder transforms are refused before replacing a selection', async t => {
  const { h } = await setup(t, 'selection', pos(0, 9), pos(0, 0));
  for (const [template, error] of [
    ['${1/(/bad/}', /Invalid snippet placeholder transform/],
    ['${1/' + 'a'.repeat(1025) + '/bad/}', /Snippet pattern is too long/],
    ['${1/./' + 'x'.repeat(65536) + '/}', /placeholder transforms exceed 64 KiB/],
  ]) {
    h.send({ type: 'command', id: 'test.insertTemplate', args: [template] });
    assert.match(await h.message(), error);
  }
  await h.stop();
});

test('completion edits keep deferred transforms with the rebased UTF-16 tabstops', async t => {
  const { h, complete } = await setup(t, '🐈\r\nfield', pos(1, 5));
  const edit = await complete('field');
  assert.equal(edit.text, '🐈\r\ntitle = title;');
  assert.deepEqual(edit.tabstops.map(({ transform, ...s }) => s), [
    stop(1, 3, 8), stop(1, 11, 16), stop(0, 17),
  ]);
  h.result(edit);
  assert.deepEqual((await transforms(h, edit, 'café')).values, ['CAFÉ']);
  await h.stop();
});

test('multiple transformed mirrors share one output budget', async t => {
  const { h, insert } = await setup(t);
  const mirror = ' ${1/(.*)/' + '$1'.repeat(129) + '/}';
  const edit = await insert('${1:ok}' + mirror + mirror);
  h.result(edit);
  assert.equal(await h.message(), true);
  const reply = await transforms(h, edit, 'z'.repeat(65536));
  assert.match(reply.error, /exceeds 16 MiB/);
  assert.equal(reply.values, undefined);
  await h.stop();
});
