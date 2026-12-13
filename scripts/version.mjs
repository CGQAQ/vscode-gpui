// Keep all published package versions in step. Run from the repository root.
import { readFileSync, writeFileSync } from 'node:fs';
import assert from 'node:assert/strict';

const next = process.argv[2];
const check = next === '--check';
assert.ok(check || /^\d+\.\d+\.\d+$/.test(next), 'Usage: node scripts/version.mjs <major.minor.patch | --check>');
const current = readFileSync('Cargo.toml', 'utf8').match(/^version = "([^"]+)"/m)[1];
const files = [
  ['ROADMAP.md', /(^\*\*Current release\*\* \[)([\d.]+)\]/m, 1],
  ['Cargo.toml', /(^version = ")([^"]+)"/m, 1],
  ['Cargo.lock', /(name = "code-gpui"\nversion = ")([^"]+)"/, 1],
  ['host/package.json', /("version": ")([^"]+)"/, 1],
  ['host/package-lock.json', /("name": "gpui-extension-host",\n\s*"version": ")([^"]+)"/g, 2],
  ['scripts/Info.plist', /(<key>CFBundle(?:ShortVersionString|Version)<\/key>\s*<string>)([^<]+)</g, 2],
];
const updates = files.map(([file, pattern, expected]) => {
  let count = 0;
  const data = readFileSync(file, 'utf8').replace(pattern, (match, prefix, version) => {
    count++;
    assert.equal(version, current, file + ' version disagrees with Cargo.toml');
    return prefix + next + match.at(-1);
  });
  assert.equal(count, expected, file);
  return [file, data];
});
if (!check) for (const [file, data] of updates) writeFileSync(file, data);
console.log('Code GPUI ' + (check ? current : next));
