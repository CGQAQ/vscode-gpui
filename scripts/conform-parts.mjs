// What parts of VS Code around the editor make of some input, as examples for
// the same parts of the app. This runs VS Code's own classes in Node.
//   node scripts/conform-parts.mjs [PART...]
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..'), host = join(root, 'host');
/** The files that the unit tests of the app read. */
const parts = {
  console: 'src/workbench/repl/cases.json',
  problems: 'src/workbench/problems/cases.json',
};
const notice = 'From the unit tests of Code - OSS, Copyright (c) Microsoft Corporation, MIT License. See host/CODE-OSS-LICENSE.txt.';
// host/build.mjs has put the sources there.
const cache = join(host, '.cache');
const name = existsSync(cache) && readdirSync(cache).find(name => /^microsoft-vscode-\w+$/.test(name));
if (!name) throw Error('Run "npm run build" in host first.');
const { build } = createRequire(join(host, 'package.json'))('esbuild');
const temp = mkdtempSync(join(tmpdir(), 'conform-'));
const names = process.argv.slice(2);
try {
  for (const part of names.length ? names : Object.keys(parts)) {
    const outfile = join(temp, part + '.cjs');
    await build({
      entryPoints: [join(root, 'scripts/conform/parts', part + '.mjs')], outfile, bundle: true, format: 'cjs', platform: 'node', target: 'node24',
      alias: { vs: join(cache, name, 'src/vs') }, packages: 'external', logLevel: 'error', define: { 'import.meta.url': '""' },
      tsconfigRaw: { compilerOptions: { experimentalDecorators: true, useDefineForClassFields: false } },
      loader: { '.css': 'empty', '.svg': 'empty', '.ttf': 'empty' }, sourcemap: 'inline',
    });
    const env = { ...process.env, NODE_PATH: join(host, 'node_modules') };
    const args = ['--enable-source-maps', '--require', join(root, 'scripts/conform/browser.cjs'), outfile];
    const { status, stdout } = spawnSync(process.execPath, args, { env, stdio: ['ignore', 'pipe', 'inherit'], maxBuffer: 1 << 28 });
    if (status !== 0) throw Error(`${part} failed`);
    // One line for each case, so that a change is easy to see.
    const { cases, ...rest } = JSON.parse(stdout);
    const head = JSON.stringify({ notice, ...rest }).slice(0, -1);
    writeFileSync(join(root, parts[part]), `${head},"cases":[\n${cases.map(item => JSON.stringify(item)).join(',\n')}\n]}\n`);
    console.log(`${part}: ${cases.length} cases`);
  }
} finally {
  rmSync(temp, { recursive: true, force: true });
}
