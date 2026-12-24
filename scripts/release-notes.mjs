// Print the notes of a release from CHANGELOG.md. With the version that was
// released before, the notes have everything since then.
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const install = `Download **CodeGPUI-VERSION-macos-arm64.dmg** for a Mac with Apple silicon and macOS 13.5 or later, or **CodeGPUI-VERSION-windows-x64-setup.exe** for Windows 10 or later.

The installers are not signed by a registered developer yet. On macOS, open the app once, then choose **Open Anyway** in **System Settings > Privacy & Security**. On Windows, choose **More info**, then **Run anyway**.
`;
// GitHub takes at most 125,000 characters.
const LIMIT = 100_000;

export function releaseNotes(changelog, version, previous, base = '') {
  const [, ...sections] = changelog.split(/^## /m);
  const all = sections.map(text => ({ version: text.split('\n', 1)[0].trim(), text: '## ' + text.trim() + '\n' }));
  const from = all.findIndex(one => one.version === version);
  if (from < 0) throw new Error('CHANGELOG.md has no entry for ' + version);
  const last = all.findIndex(one => one.version === previous);
  const parts = [install.replaceAll('VERSION', version)];
  let length = parts[0].length;
  for (const { text } of all.slice(from, last > from ? last : from + 1)) {
    // Links to files work only on the pages of the repository.
    const part = text.replace(/\]\((?!https?:|#)([^)\s]+)\)/g, (_, path) => `](${base}${path})`);
    if (parts.length > 1 && length + part.length > LIMIT) {
      parts.push(`See the [changelog](${base}CHANGELOG.md) for earlier versions.\n`);
      break;
    }
    length += part.length;
    parts.push(part);
  }
  return parts.join('\n');
}

if (import.meta.main ?? process.argv[1] === import.meta.filename) {
  const [version, previous] = process.argv.slice(2);
  if (!version) throw new Error('Usage: node scripts/release-notes.mjs <version> [previous version]');
  const { GITHUB_SERVER_URL: server = 'https://github.com', GITHUB_REPOSITORY: name } = process.env;
  const base = name ? `${server}/${name}/blob/v${version}/` : '';
  const changelog = readFileSync(join(resolve(import.meta.dirname, '..'), 'CHANGELOG.md'), 'utf8');
  process.stdout.write(releaseNotes(changelog, version, previous, base));
}
