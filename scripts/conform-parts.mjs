// What parts of VS Code around the editor make of some input, as examples for
// the same parts of the app. This runs VS Code's own classes in Node.
//   node scripts/conform-parts.mjs [PART[=OTHER_FILE]...]
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..'), host = join(root, 'host');
/** The files that the unit tests of the app read. */
const parts = {
  groups: 'src/workbench/groups/cases.json',
  console: 'src/workbench/repl/cases.json',
  comments: 'src/workbench/comment_threads/cases.json',
  problems: 'src/workbench/problems/cases.json',
  cells: 'src/workbench/notebook/cases/cells.json',
  find: 'src/workbench/notebook/cases/find.json',
  outline: 'src/workbench/notebook/cases/outline.json',
  sticky: 'src/workbench/notebook/cases/sticky.json',
  changes: 'src/workbench/source_control/changes/cases.json',
  lanes: 'src/workbench/source_control/graph/cases/lanes.json',
  merge: 'src/workbench/source_control/merge/model/cases.json',
};
const notice = 'From the unit tests of Code - OSS, Copyright (c) Microsoft Corporation, MIT License. See host/CODE-OSS-LICENSE.txt.';
// host/build.mjs has put the sources there.
const cache = join(host, '.cache');
const sources = existsSync(cache) && readdirSync(cache).find(name => /^microsoft-vscode-\w+$/.test(name));
if (!sources) throw Error('Run "npm run build" in host first.');
const { build } = createRequire(join(host, 'package.json'))('esbuild');
const temp = mkdtempSync(join(tmpdir(), 'conform-'));
const names = process.argv.slice(2);
try {
  for (const name of names.length ? names : Object.keys(parts)) {
    const [part, file = join(root, parts[name])] = name.split('=');
    const outfile = join(temp, part + '.cjs');
    await build({
      entryPoints: [join(root, 'scripts/conform/parts', part + '.mjs')], outfile, bundle: true, format: 'cjs', platform: 'node', target: 'node24',
      alias: { vs: join(cache, sources, 'src/vs'), sinon: join(root, 'scripts/conform/sinon.cjs') }, packages: 'external', logLevel: 'error', define: { 'import.meta.url': '""' },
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
    writeFileSync(file, `${head},"cases":[\n${cases.map(item => JSON.stringify(item)).join(',\n')}\n]}\n`);
    console.log(`${part}: ${cases.length} cases`);
  }
} finally {
  rmSync(temp, { recursive: true, force: true });
}
