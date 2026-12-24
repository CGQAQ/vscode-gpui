import assert from 'node:assert/strict';
import test from 'node:test';
import { insideBlocks, lastUses, withoutTexts } from '../src/last-uses.mjs';

const js = { line: '//', block: ['/*', '*/'] }, python = { line: '#' };
const lines = text => [...insideBlocks(text.split('\n'))];
const pythonLines = text => [...insideBlocks(text.split('\n'), true)];

test('comments and texts are left out, and what is after them keeps its place', () => {
  const seen = (text, comments = js) => withoutTexts(text, comments).replaceAll('\0', '·');
  assert.equal(seen('a // b\nc'), 'a ····\nc');
  assert.equal(seen('a /* b\nc */ d'), 'a ····\n···· d');
  assert.equal(seen('"a\\"b" + c'), '······ + c');
  assert.equal(seen('`a\nb` c'), '··\n·· c');
  assert.equal(seen("it's\nb"), "it's\nb");
  assert.equal(seen('"""a\n"b" """ c', python), '····\n······· c');
  assert.equal(seen("x = 'a' # b", python), 'x = ··· ···');
  assert.equal(seen('a # b', undefined), 'a # b');
});

test('functions and classes have variables of their own', () => {
  assert.deepEqual(pythonLines('a\ndef f(a):\n  a\n\n  a\nb'), [1, 2, 3, 4]);
  assert.deepEqual(pythonLines('async def f(\n    a,\n):\n  a\nb\nclass C:\n  a'), [0, 1, 2, 3, 5, 6]);
  assert.deepEqual(pythonLines('if a:\n  b\ndefine = 1'), []);
  assert.deepEqual(lines('a\nfunction f() {\n  if (a) {\n  }\n}\nb'), [1, 2, 3, 4]);
  assert.deepEqual(lines('if (a) {\n  b\n}\nfor (;;) {\n}'), []);
  assert.deepEqual(lines('const f = () => {\n  a\n}\nc'), [0, 1, 2]);
  assert.deepEqual(lines('if (a) {\n  function f() {\n    a\n  }\n  b\n}'), [1, 2, 3]);
});

test('a variable has its value where it comes last', () => {
  const variables = [{ name: 'a', value: '1' }, { name: 'b', value: '"x"' }, { name: 'a', value: '2' }, { name: 'none', value: '3' }];
  const uses = (text, ...rest) => lastUses(text, variables, js, ...rest).map(({ line, column, text }) => `${line}:${column} ${text}`);
  assert.deepEqual(uses('a = 1\nb = "a"\nc = a + a // b'), ['3:5 a = 1', '2:1 b = "x"']);
  assert.deepEqual(uses('ab + $a + a.b'), ['1:11 a = 1', '1:13 b = "x"']);
  assert.deepEqual(uses('a\n'.repeat(5000)), []);
  assert.deepEqual(uses('a' + ' '.repeat(10_000)), []);
  assert.equal(uses('a({'.repeat(3000) + 'b').length, 2);
});
