import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { identity } from '../src/machine-id.mjs';

test('a data folder gets a random number when somebody asks for it', t => {
  const [one, two] = [0, 1].map(() => mkdtempSync(join(tmpdir(), 'code-gpui-id-')));
  t.after(() => [one, two].forEach(dir => rmSync(dir, { recursive: true, force: true })));
  const file = join(one, 'machine-id'), first = identity(one);
  assert.ok(Date.now() - new Date(first.firstSessionDate).getTime() < 60_000);
  assert.ok(!existsSync(file));
  assert.match(first.machineId, /^[\da-f]{64}$/);
  assert.equal(first.devDeviceId, first.machineId);
  assert.equal(readFileSync(file, 'utf8').trim(), first.machineId);
  assert.deepEqual(JSON.parse(JSON.stringify(first)), { dataDir: one, sessionId: first.sessionId });
  const later = identity(one);
  assert.equal(later.machineId, first.machineId);
  assert.notEqual(later.sessionId, first.sessionId);
  assert.notEqual(identity(two).machineId, first.machineId);
  // Without the file, or with something else in it, there is a new one.
  writeFileSync(file, 'nothing');
  const fresh = identity(one).machineId;
  assert.match(fresh, /^[\da-f]{64}$/);
  assert.notEqual(fresh, first.machineId);
  assert.equal(identity(one).machineId, fresh);
  assert.match(identity(join(one, 'machine-id', 'no')).machineId, /^[\da-f]{64}$/);
});
