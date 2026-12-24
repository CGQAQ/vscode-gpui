import assert from 'node:assert/strict';
import test from 'node:test';
import { createWordSegments } from '../src/word-segments.mjs';

test('words of languages without spaces have places in bytes', () => {
  const words = createWordSegments();
  const texts = (locales, line) => {
    const [offsets] = words(locales, [line]);
    const bytes = Buffer.from(line);
    return Array.from({ length: offsets.length / 2 }, (_, n) => bytes.subarray(offsets[2 * n], offsets[2 * n + 1]).toString());
  };
  assert.deepEqual(texts(['ja'], '/* これはテストです */'), ['これ', 'は', 'テスト', 'です']);
  assert.deepEqual(texts(['ja'], '😀 a.b c'), ['a.b', 'c']);
  assert.deepEqual(texts(['no such place', 'ja'], 'これは'), ['これ', 'は']);
  // Without a known language only separators count.
  assert.deepEqual(words(['no such place'], ['これは', '']), [[], []]);
  assert.deepEqual(words([], ['one']), [[]]);
});
