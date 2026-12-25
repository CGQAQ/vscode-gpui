// Our own Git extension. It has the API of the one that comes with VS Code,
// and its library that runs Git and reads what it says. The rest of that
// extension stays out, because the window does all this itself.
import { build } from 'esbuild';
import { copyFileSync, existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { root, sha256, source } from './code-oss.mjs';
import { unpack } from './unpack.mjs';

const output = 'dist/git';
// The same for another computer, where it also runs Git. Nothing here uses it.
const there = 'dist/git-there';

export async function buildGit(license) {
  const marker = `${source}/.extracted-git-${sha256}`;
  if (!existsSync(marker)) {
    unpack([root + '/extensions/git/src']);
    writeFileSync(marker, '');
  }
  mkdirSync(output, { recursive: true });
  // The host reaches the same bridge, so it is a file of its own.
  for (const file of ['bridge.cjs', 'package.json']) copyFileSync('src/git/' + file, output + '/' + file);
  const standIn = name => resolve('stand-ins', name + '.mjs');
  const shared = {
    platform: 'node', format: 'cjs', bundle: true, tsconfigRaw: { compilerOptions: { experimentalDecorators: true } }, logLevel: 'warning',
    banner: { js: `/* With parts of Code - OSS Git\n${license}\n*/` },
    alias: {
      'vs-git': resolve(source, 'extensions/git/src'), child_process: resolve('src/git/process.mjs'),
      '@vscode/extension-telemetry': standIn('telemetry'), byline: standIn('byline'), 'file-type': standIn('file-type'), which: standIn('which'),
    },
  };
  await build({ ...shared, entryPoints: ['src/git/extension.mjs'], outfile: output + '/extension.cjs', target: 'node24', external: ['vscode', './bridge.cjs'] });
  mkdirSync(there, { recursive: true });
  for (const file of ['helper.cjs', 'package.json']) copyFileSync('src/git/there/' + file, there + '/' + file);
  await build({
    ...shared, entryPoints: ['src/git/there/extension.mjs'], outfile: there + '/extension.cjs',
    // Servers can be older than this app. The file goes over the line.
    target: 'node22', external: ['vscode'], minifySyntax: true, minifyWhitespace: true,
  });
}
