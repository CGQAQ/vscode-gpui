// Our own Git extension. It has the API of the one that comes with VS Code,
// and its library that runs Git and reads what it says. The rest of that
// extension stays out, because the window does all this itself.
import { build } from 'esbuild';
import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { archive, root, sha256, source } from './code-oss.mjs';

const output = 'dist/git';

export async function buildGit(utf8, license) {
  const marker = `${source}/.extracted-git-${sha256}`;
  if (!existsSync(marker)) {
    execFileSync('tar', ['xzf', archive, ...utf8, '-C', '.cache', root + '/extensions/git/src'], { stdio: 'inherit' });
    writeFileSync(marker, '');
  }
  mkdirSync(output, { recursive: true });
  // The host reaches the same bridge, so it is a file of its own.
  for (const file of ['bridge.cjs', 'package.json']) copyFileSync('src/git/' + file, output + '/' + file);
  const standIn = name => resolve('stand-ins', name + '.mjs');
  await build({
    entryPoints: ['src/git/extension.mjs'], outfile: output + '/extension.cjs',
    platform: 'node', format: 'cjs', target: 'node24', external: ['vscode', './bridge.cjs'], bundle: true,
    tsconfigRaw: { compilerOptions: { experimentalDecorators: true } }, logLevel: 'warning',
    banner: { js: `/* With parts of Code - OSS Git\n${license}\n*/` },
    alias: {
      'vs-git': resolve(source, 'extensions/git/src'), child_process: resolve('src/git/process.mjs'),
      '@vscode/extension-telemetry': standIn('telemetry'), byline: standIn('byline'), 'file-type': standIn('file-type'), which: standIn('which'),
    },
  });
}
