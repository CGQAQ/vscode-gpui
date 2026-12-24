// Runs the tests that VS Code has for its extension API inside the app. The
// tests come from the pinned archive of Code - OSS, nothing is downloaded.
import { cp, mkdir, mkdtemp, readFile, readdir, realpath, rm, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { root as source } from '../host/code-oss.mjs';
import { unpack } from '../host/unpack.mjs';
import { isolated } from './desktop-checks.mjs';

const root = resolve(import.meta.dirname, '..');
const own = join(import.meta.dirname, 'api-tests');
const usage = `node scripts/api-tests.mjs [FILES] [TESTS] [--several] [--binary FILE] [--minutes 30]
Build with cargo build --features smoke and build host/dist first.
FILES and TESTS are regular expressions for the names of files and tests, for example
    node scripts/api-tests.mjs "^workspace.test" "applyEdit"
--several runs the tests for a workspace with several folders.
Ends with an error if the result differs from scripts/api-tests/failing.json.
All results and the questions of the app are in target/api-tests.`;

// Chat, language models, the browser of VS Code, and two that need packages
// or files outside of the bundle.
const left = /^(chat|lm|browser|proxy|module)\./;

async function bundle(home, several, files) {
  const folder = several ? 'workspace-tests' : 'singlefolder-tests';
  const found = (await readdir(join(home, 'src', folder)))
    .filter(name => name.endsWith('.test.ts') && !left.test(name) && files.test(name));
  if (!found.length) throw new Error('No file with this name.');
  // Two folders below the workspace, as VS Code compiles them.
  const out = join(home, 'out', folder);
  const prefix = several ? 'several/' : '';
  const entry = [
    `const { start } = require(${JSON.stringify(join(own, 'runner.js'))});`,
    `const { activate } = require('./src/extension');`,
    `exports.activate = context => { activate(context); start(context, [`,
    ...found.map(name => `['${prefix}${name}', () => require('./src/${folder}/${name.slice(0, -3)}')],`),
    `], require('../options.json').tests); };`,
  ].join('\n');
  const { build } = createRequire(join(root, 'host', 'package.json'))('esbuild');
  await build({
    stdin: { contents: entry, resolveDir: home, loader: 'js' }, outfile: join(out, 'extension.js'),
    bundle: true, platform: 'node', format: 'cjs', sourcemap: 'inline', logLevel: 'error',
    banner: { js: '"use strict";' }, external: ['vscode', '../options.json'],
    plugins: [{
      name: 'mocha', setup(build) {
        build.onResolve({ filter: /^mocha$/ }, () => ({ path: 'mocha', namespace: 'none' }));
        build.onLoad({ filter: /.*/, namespace: 'none' }, () => ({ contents: '' }));
      },
    }],
  });
  const manifest = JSON.parse(await readFile(join(home, 'package.json'), 'utf8'));
  manifest.activationEvents = ['*'];
  manifest.main = `./out/${folder}/extension`;
  await writeFile(join(home, 'package.json'), JSON.stringify(manifest));
}

/** What differs from the list of known failures, as [what, name, reason]. */
export function compare(rows, failing) {
  const known = new Map(failing.flatMap(({ why, tests }) => tests.map(name => [name, why])));
  return rows.filter(row => row.test && row.result !== 'skip').flatMap(({ test, result, error }) => {
    const why = known.get(test);
    if (result === 'fail') return why === undefined ? [['fails', test, error]] : [];
    return why === undefined ? [] : [['passes now', test, why]];
  });
}

async function main(args) {
  const named = name => {
    const at = args.indexOf(name);
    return at < 0 ? undefined : args.splice(at, 2)[1];
  };
  const target = resolve(root, process.env.CARGO_TARGET_DIR || 'target');
  const binary = resolve(named('--binary') ?? join(target, 'debug', process.platform === 'win32' ? 'code-gpui.exe' : 'code-gpui'));
  const minutes = +(named('--minutes') ?? 30);
  const several = args.includes('--several');
  const [files = '.', tests = '.'] = args.filter(arg => arg !== '--several');
  // Outside of the repository, whose ignore files would hide the test files.
  const temp = await mkdtemp(join(await realpath(tmpdir()), 'gpui-api-'));
  try {
    const path = source + '/extensions/vscode-api-tests';
    unpack([path], temp);
    const home = join(temp, path);
    await bundle(home, several, new RegExp(files));
    await writeFile(join(home, 'out', 'options.json'), JSON.stringify({ tests, several, minutes }));
    const result = await isolated(binary, ['--smoke-test'], {
      timeoutMs: minutes * 60000 + 30000, vars: { CODE_GPUI_API_TESTS: home },
    });
    const results = join(target, 'api-tests');
    await mkdir(results, { recursive: true });
    await writeFile(join(results, 'output.txt'), result.stdout + result.stderr);
    for (const name of ['results.jsonl', 'questions.txt']) {
      await cp(join(home, 'out', name), join(results, name)).catch(() => rm(join(results, name), { force: true }));
    }
    const text = await readFile(join(results, 'results.jsonl'), 'utf8').catch(() => '');
    const rows = text.split('\n').filter(Boolean).map(line => JSON.parse(line));
    const count = kind => rows.filter(row => row.result === kind).length;
    console.log(`${count('pass')} passed, ${count('fail')} failed, ${count('skip')} left out`);
    const changes = compare(rows, JSON.parse(await readFile(join(own, 'failing.json'), 'utf8')));
    for (const [what, name, reason] of changes) {
      const lines = String(reason).split('\n').filter(line => !line.includes('node:internal')).slice(0, 6);
      console.log(`\n${what}: ${name}\n    ${lines.join('\n    ')}`);
    }
    if (!rows.at(-1)?.end) {
      console.log('The tests did not end. ' + (result.reason ?? result.stderr.slice(-2000)));
      process.exitCode = 1;
    }
    if (changes.length) process.exitCode = 1;
    else console.log('As listed in scripts/api-tests/failing.json.');
  } finally {
    await rm(temp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  }
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  if (args.includes('--help')) console.log(usage);
  else await main(args);
}
