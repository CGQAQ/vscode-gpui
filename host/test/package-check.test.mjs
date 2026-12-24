import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { resolve } from 'node:path';
import test from 'node:test';

// Installers run this at the end of their build, where nobody wants to find
// out that it expects something old.
test('the check of installers passes with the host of the project', () => {
  const { status, stdout, stderr } = spawnSync(process.execPath, [resolve('../scripts/smoke-package.mjs'), '--unpacked'],
    { encoding: 'utf8', windowsHide: true });
  assert.equal(status, 0, stderr);
  assert.match(stdout, /Bundled Node verified/);
  assert.match(stdout, /Bundled TextMate and Oniguruma verified/);
});
