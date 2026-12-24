import assert from 'node:assert/strict';
import test from 'node:test';
import { releaseNotes } from './release-notes.mjs';

const log = `# Milestones

## 1.3.0

Third, with a [guide](docs/guide.md) and a [site](https://example.com/a).

## 1.2.0

Second.

## 1.1.0

First.
`;

test('notes have one version, or all since the last release', () => {
  const one = releaseNotes(log, '1.3.0');
  assert.match(one, /CodeGPUI-1\.3\.0-macos-arm64\.dmg.*CodeGPUI-1\.3\.0-windows-x64-setup\.exe/);
  assert.match(one, /## 1\.3\.0\n\nThird/);
  assert.doesNotMatch(one, /Second/);
  const more = releaseNotes(log, '1.3.0', '1.1.0');
  assert.match(more, /Third[^]*## 1\.2\.0\n\nSecond\.\n$/);
  assert.doesNotMatch(more, /First/);
  // A version that is not in the list, or a newer one, does not matter.
  assert.equal(releaseNotes(log, '1.3.0', '0.9.0'), one);
  assert.doesNotMatch(releaseNotes(log, '1.2.0', '1.3.0'), /Third|First/);
  assert.throws(() => releaseNotes(log, '2.0.0'), /no entry for 2\.0\.0/);
});

test('links lead to the files of that version', () => {
  const text = releaseNotes(log, '1.3.0', '', 'https://example.com/blob/v1.3.0/');
  assert.match(text, /\[guide\]\(https:\/\/example\.com\/blob\/v1\.3\.0\/docs\/guide\.md\)/);
  assert.match(text, /\[site\]\(https:\/\/example\.com\/a\)/);
});

test('very long notes end with a link to the rest', () => {
  const long = Array.from({ length: 30 }, (_, n) => `## 1.${30 - n}.0\n\n${'word '.repeat(2000)}\n`).join('\n');
  const text = releaseNotes('# Milestones\n\n' + long, '1.30.0', '1.1.0', 'base/');
  assert.ok(text.length < 125_000);
  assert.match(text, /See the \[changelog\]\(base\/CHANGELOG\.md\) for earlier versions\.\n$/);
});
