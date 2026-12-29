// Runs the tests that VS Code has for its extension API inside the app. The
// tests come from the pinned archive of Code - OSS, nothing is downloaded.
import { appendFile, mkdir, mkdtemp, readFile, readdir, realpath, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, relative, resolve } from 'node:path';
import { root as source } from '../host/code-oss.mjs';
import { unpack } from '../host/unpack.mjs';
import { bundle } from './api-tests/bundle.mjs';
import { isolated } from './desktop-checks.mjs';

const root = resolve(import.meta.dirname, '..');
const own = join(import.meta.dirname, 'api-tests');
const usage = `node scripts/api-tests.mjs [FILES] [TESTS] [--several] [--extensions NAMES] [--binary FILE] [--minutes 30]
Build with cargo build --features smoke and build host/dist first.
FILES and TESTS are regular expressions for the names of files and tests, for example
    node scripts/api-tests.mjs "^workspace.test" "applyEdit"
--several runs the tests for a workspace with several folders.
--extensions runs those of the built-in extensions instead, for example
    node scripts/api-tests.mjs --extensions "^(emmet|npm)$"
Ends with an error if the result differs from the list in scripts/api-tests:
failing.json, or extensions.json for those of extensions.
All results and the questions of the app are in target/api-tests or
target/extension-tests.`;

// Chat, language models with their tools for browser tabs, and two that need
// packages or files outside of the bundle.
const left = /^(chat|lm|browser\.tools|proxy|module)\./;

/** The tests of the extension API become an extension of their own. */
async function prepare(home, several, files) {
  const folder = several ? 'workspace-tests' : 'singlefolder-tests';
  const found = (await readdir(join(home, 'src', folder)))
    .filter(name => name.endsWith('.test.ts') && !left.test(name) && files.test(name));
  if (!found.length) throw new Error('No file with this name.');
  // Two folders below the workspace, as VS Code compiles them.
  await bundle({
    folder: home, outfile: join(home, 'out', folder, 'extension.js'), plain: true,
    load: found.map(name => [(several ? 'several/' : '') + name, `src/${folder}/${name.slice(0, -3)}`]),
  });
  const manifest = JSON.parse(await readFile(join(home, 'package.json'), 'utf8'));
  manifest.activationEvents = ['*'];
  manifest.main = `./out/${folder}/extension`;
  await writeFile(join(home, 'package.json'), JSON.stringify(manifest));
  return several ? 'testworkspace.code-workspace' : 'testWorkspace';
}

/** Those of a built-in extension become an extension beside it. */
async function prepareBuiltIn(home, name, extension, files) {
  const folder = join(home, extension.tests ?? 'src/test');
  const all = (await readdir(folder, { recursive: true })).map(path => path.replaceAll('\\', '/'))
    .filter(path => path.endsWith('.test.ts') && files.test(path));
  const why = path => extension.left?.find(([wrong]) => wrong.test(path))?.[1];
  for (const [words, paths] of Map.groupBy(all.filter(why), why)) {
    console.log(`${name} without ${paths.map(path => path.slice(0, -8)).join(', ')}. ${words}`);
  }
  const found = all.filter(path => !why(path));
  if (!found.length) return;
  await bundle({
    ...extension, folder: home, outfile: join(home, 'out/tests/extension.js'),
    load: found.sort().map(path => [`${name}/${path}`, relative(home, join(folder, path)).replaceAll('\\', '/').slice(0, -3)]),
  });
  const { engines, enabledApiProposals } = JSON.parse(await readFile(join(home, 'package.json'), 'utf8'));
  await writeFile(join(home, 'package.json'), JSON.stringify({
    name: 'tests', publisher: 'code-gpui', version: '1.0.0', engines, enabledApiProposals,
    activationEvents: ['*'], main: './out/tests/extension',
  }));
  const workspace = extension.workspace ?? 'testWorkspace';
  await mkdir(join(home, workspace), { recursive: true });
  return workspace;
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
  const several = args.includes('--several'), wanted = named('--extensions');
  const [files = '.', tests = '.'] = args.filter(arg => arg !== '--several');
  const results = join(target, wanted ? 'extension-tests' : 'api-tests');
  await rm(results, { recursive: true, force: true });
  await mkdir(results, { recursive: true });
  const run = { binary, minutes, results, tests, builtIn: Boolean(wanted) };
  if (!wanted) {
    await one(run, 'vscode-api-tests', home => prepare(home, several, new RegExp(files)));
  } else {
    // Their builds look for files from there.
    process.chdir(join(root, 'host'));
    const { extensions } = await import('./api-tests/extensions.mjs');
    for (const [name, extension] of Object.entries(extensions)) {
      if (!new RegExp(wanted).test(name)) continue;
      await one(run, name, home => prepareBuiltIn(home, name, extension, new RegExp(files)), extension);
    }
  }
  await report(results, wanted ? 'extensions.json' : 'failing.json');
}

/** Runs the tests of one folder of extensions in the app, or only with Node.js. */
async function one({ binary, minutes, results, tests, builtIn }, name, prepare, { node, seconds } = {}) {
  // Outside of the repository, whose ignore files would hide the test files.
  const temp = await mkdtemp(join(await realpath(tmpdir()), 'gpui-api-'));
  try {
    const path = `${source}/extensions/${name}`;
    unpack([path], temp);
    const home = join(temp, path), workspace = await prepare(home);
    if (!workspace) return;
    await writeFile(join(home, 'out', 'options.json'), JSON.stringify({ tests, minutes, workspace, seconds }));
    const vars = { CODE_GPUI_API_TESTS: home, CODE_GPUI_HOST: join(root, 'host'), ...builtIn && { CODE_GPUI_EXTENSION_TESTS: '1' } };
    const result = await (node ? isolated(process.execPath, ['-e', 'require(process.argv[1]).activate({})', join(home, 'out/tests/extension.js')], {
      timeoutMs: minutes * 60000, vars,
    }) : isolated(binary, ['--smoke-test'], { timeoutMs: minutes * 60000 + 30000, vars }));
    await appendFile(join(results, 'output.txt'), result.stdout + result.stderr);
    for (const name of ['results.jsonl', 'questions.txt']) {
      await appendFile(join(results, name), await readFile(join(home, 'out', name), 'utf8').catch(() => ''));
    }
    const rows = await readFile(join(home, 'out/results.jsonl'), 'utf8').catch(() => '');
    if (/^\{"end":true\}$/m.test(rows)) return;
    console.log(`The tests of ${name} did not end. ${result.reason ?? result.stderr.slice(-2000)}`);
    process.exitCode = 1;
  } finally {
    await rm(temp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  }
}

async function report(results, list) {
  const text = await readFile(join(results, 'results.jsonl'), 'utf8').catch(() => '');
  const rows = text.split('\n').filter(Boolean).map(line => JSON.parse(line));
  const count = kind => rows.filter(row => row.result === kind).length;
  console.log(`${count('pass')} passed, ${count('fail')} failed, ${count('skip')} left out`);
  const changes = compare(rows, JSON.parse(await readFile(join(own, list), 'utf8')));
  for (const [what, name, reason] of changes) {
    const lines = String(reason).split('\n').filter(line => !line.includes('node:internal')).slice(0, 6);
    console.log(`\n${what}: ${name}\n    ${lines.join('\n    ')}`);
  }
  if (changes.length) process.exitCode = 1;
  else console.log(`As listed in scripts/api-tests/${list}.`);
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  if (args.includes('--help')) console.log(usage);
  else await main(args);
}
