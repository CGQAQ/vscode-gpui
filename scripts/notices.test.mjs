import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';

test('the notices start with the license of the app and have each other text once', t => {
  const dir = mkdtempSync(join(tmpdir(), 'gpui-notices-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const add = (name, license, text) => {
    mkdirSync(join(dir, name));
    writeFileSync(join(dir, name, 'LICENSE'), text);
    return { id: name, name, version: '1.2.3', license, manifest_path: join(dir, name, 'Cargo.toml') };
  };
  const packages = [
    add('app', 'BSD-3-Clause', 'not read'), add('first', 'MIT', 'Shared words\n'), add('second', 'MPL-2.0', 'Shared words'),
  ];
  const run = spawnSync(process.execPath, [join(import.meta.dirname, 'notices.mjs'), dir], {
    encoding: 'utf8', input: JSON.stringify({ packages, resolve: { root: 'app' } }),
  });
  assert.equal(run.stderr, '');
  assert.equal(run.stdout, '1.2.3');
  const text = readFileSync(join(dir, 'THIRD-PARTY-NOTICES.txt'), 'utf8');
  assert.match(text, /^Code GPUI 1\.2\.3\n\nBSD 3-Clause License\n\nCopyright \(c\) \d{4}, /);
  assert.match(text, /\nWhat others have made\n\nCode GPUI includes Code - OSS from Microsoft\./);
  assert.match(text, /\nsecond 1\.2\.3 {3}MPL-2\.0 {3}\n/);
  assert.equal(text.split('Shared words').length, 2);
  assert.match(text, /\nfirst 1\.2\.3, second 1\.2\.3\n\nShared words\n/);
  assert.doesNotMatch(text, /not read/);
});
