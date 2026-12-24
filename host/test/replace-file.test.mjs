import assert from 'node:assert/strict';
import test from 'node:test';
import { replaceFile } from '../src/replace-file.mjs';

test('a file that another program reads is replaced a moment later', async () => {
  let tries = 0;
  const fails = (times, code) => async (from, to) => {
    if (tries++ < times) throw Object.assign(new Error(code), { code });
    return [from, to];
  };
  assert.deepEqual(await replaceFile('a', 'b', fails(2, 'EPERM')), ['a', 'b']);
  assert.equal(tries, 3);
  tries = 0;
  await assert.rejects(replaceFile('a', 'b', fails(9, 'ENOENT')), { code: 'ENOENT' });
  assert.equal(tries, 1);
});
