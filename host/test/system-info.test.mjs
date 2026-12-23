import assert from 'node:assert/strict';
import os from 'node:os';
import test from 'node:test';
import { systemInfo } from '../src/system-info.mjs';

test('a report describes the computer and not its user', () => {
  const info = systemInfo('1.140.0');
  assert.deepEqual(Object.keys(info).sort(), ['api', 'cpus', 'load', 'memory', 'os', 'type']);
  assert.equal(info.api, '1.140.0');
  assert.match(info.os, /^\S+ \S+ \S+/);
  assert.match(info.memory, /^\d+\.\d\dGB \(\d+\.\d\dGB free\)$/);
  const text = JSON.stringify(info);
  assert.ok(!text.includes(os.hostname()), text);
  assert.ok(!text.includes(JSON.stringify(os.homedir()).slice(1, -1)), text);
});
