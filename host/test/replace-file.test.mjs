import assert from 'node:assert/strict';
import test from 'node:test';
import { replaceFile, replaceFileSync } from '../src/replace-file.mjs';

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

test('settings wait for another program, too', { skip: process.platform !== 'win32' && 'Only Windows locks files' }, () => {
  let tries = 0;
  const fails = (times, code) => (from, to) => {
    if (tries++ < times) throw Object.assign(new Error(code), { code });
    return [from, to];
  };
  assert.deepEqual(replaceFileSync('a', 'b', fails(3, 'EBUSY')), ['a', 'b']);
  tries = 0;
  assert.throws(() => replaceFileSync('a', 'b', fails(9, 'EPERM')), { code: 'EPERM' });
  assert.equal(tries, 8);
  tries = 0;
  assert.throws(() => replaceFileSync('a', 'b', fails(9, 'ENOENT')), { code: 'ENOENT' });
  assert.equal(tries, 1);
});
