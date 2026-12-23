// The file icon themes of the verified Code - OSS archive. The window reads
// them itself, so they are there without an extension host too.
import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { archive, root, sha256, source } from './code-oss.mjs';

const packages = ['theme-seti', 'theme-defaults', 'theme-modern-icons'];

export function buildIcons(utf8, output = 'dist/icons') {
  const marker = join(source, '.extracted-icons-' + sha256);
  if (!existsSync(marker)) {
    execFileSync('tar', ['xzf', archive, ...utf8, '-C', '.cache', ...packages.map(name => `${root}/extensions/${name}`)],
      { stdio: 'inherit' });
    writeFileSync(marker, '');
  }
  rmSync(output, { recursive: true, force: true });
  for (const name of packages) {
    const from = join(source, 'extensions', name), to = join(output, name);
    const manifest = JSON.parse(readFileSync(join(from, 'package.json'), 'utf8'));
    const { publisher, displayName, version, contributes: { iconThemes } } = manifest;
    mkdirSync(to, { recursive: true });
    // Only the icons. The window has the color themes already.
    writeFileSync(join(to, 'package.json'), JSON.stringify(
      { name: manifest.name, displayName, version, publisher, contributes: { iconThemes } }));
    copyFileSync(join(from, 'package.nls.json'), join(to, 'package.nls.json'));
    for (const folder of new Set(iconThemes.map(({ path }) => dirname(path)))) {
      for (const file of readdirSync(join(from, folder), { recursive: true, withFileTypes: true })) {
        if (!file.isFile() || !/\.(?:json|svg|woff)$/.test(file.name)) continue;
        const target = join(to, file.parentPath.slice(join(from).length));
        mkdirSync(target, { recursive: true });
        copyFileSync(join(file.parentPath, file.name), join(target, file.name));
      }
    }
  }
}
