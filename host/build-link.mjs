// The process that holds the connection to another computer.
import { build } from 'esbuild';
import { resolve } from 'node:path';
import { source, version } from './code-oss.mjs';

export const buildLink = license => build({
  entryPoints: { link: 'src/remote/main.mjs' },
  outdir: 'dist',
  outExtension: { '.js': '.mjs' },
  bundle: true,
  format: 'esm',
  target: 'node24',
  platform: 'node',
  packages: 'external',
  alias: { vs: resolve(source, 'src/vs') },
  tsconfigRaw: { compilerOptions: { experimentalDecorators: true } },
  banner: { js: `/* Includes Code - OSS ${version}\n${license}\n*/` },
  logLevel: 'info',
});

if (import.meta.main ?? process.argv[1] === import.meta.filename) {
  const { readFileSync } = await import('node:fs');
  process.chdir(import.meta.dirname);
  await buildLink(readFileSync('CODE-OSS-LICENSE.txt', 'utf8'));
}
