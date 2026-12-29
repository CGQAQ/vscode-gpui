// What functions of VS Code return, as examples for those that the app has
// written itself. The tests in Rust read them.
//   node scripts/conform-functions.mjs [GROUP...]                write the examples
//   node scripts/conform-functions.mjs many GROUP COUNT SEED OUT  random ones, to look for differences
//   node scripts/conform-functions.mjs calls PLAN OUT             what VS Code's own tests call
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..'), host = join(root, 'host');
const groups = { names: 'src/workspace/conform/names.json', terminal: 'src/terminal/conform/terminal.json', shortcuts: 'src/workbench/menus/user/shortcuts/conform/shortcuts.json',
  settings: 'src/workbench/settings/conform/settings.json', matching: 'src/workbench/conform/matching.json' };
const notice = 'Results of functions of Code - OSS, Copyright (c) Microsoft Corporation, MIT License. See host/CODE-OSS-LICENSE.txt.';
const require = createRequire(import.meta.url);
const [first, ...rest] = process.argv.slice(2);
const temp = mkdtempSync(join(tmpdir(), 'conform-'));

/** The modules that a group names, for Node. Some look at the system when they start. */
async function load(group, system) {
  const { modules, examples, many } = require(`./conform/${group}.cjs`);
  const name = readdirSync(join(host, '.cache')).find(name => /^microsoft-vscode-\w+$/.test(name));
  if (!name) throw Error('Run "npm run build" in host first.');
  const source = join(host, '.cache', name, 'src/vs'), out = join(temp, `${group}.cjs`);
  await createRequire(join(host, 'package.json'))('esbuild').build({
    stdin: { contents: Object.entries(modules).map(([name, path]) => `exports.${name} = require(${JSON.stringify(join(source, path))});`).join('\n'), resolveDir: source, loader: 'js' },
    outfile: out, bundle: true, format: 'cjs', platform: 'node', target: 'node24', logLevel: 'error', define: { 'import.meta.url': '""' },
    tsconfigRaw: { compilerOptions: { experimentalDecorators: true, useDefineForClassFields: false } },
    loader: { '.css': 'empty', '.svg': 'empty', '.ttf': 'empty' }, packages: 'external',
  });
  page();
  if (system) Object.defineProperty(process, 'platform', { value: system });
  delete require.cache[require.resolve(out)];
  return { code: require(out), examples, many };
}

/** A page for the modules that want one. */
function page() {
  const element = () => ({ style: {}, setAttribute() {}, appendChild() {} });
  globalThis.window ??= globalThis;
  globalThis.addEventListener ??= () => {};
  globalThis.location ??= { href: '' };
  globalThis.HTMLElement ??= class {};
  globalThis.customElements ??= { get() {}, define() {} };
  globalThis.document ??= { createElement: element, createTextNode: element, addEventListener() {}, body: element(), head: element(), documentElement: {} };
  globalThis.matchMedia ??= () => ({ matches: false, addEventListener() {} });
}

/** Numbers that are the same each time. */
function numbers(seed) {
  return () => {
    seed = seed + 0x6D2B79F5 | 0;
    let t = Math.imul(seed ^ seed >>> 15, 1 | seed);
    t = t + Math.imul(t ^ t >>> 7, 61 | t) ^ t;
    return ((t ^ t >>> 14) >>> 0) / 4294967296;
  };
}

/** One example for each line. */
function write(file, sections) {
  const lines = list => `[\n${list.map(x => JSON.stringify(x)).join(',\n')}\n]`;
  const all = Object.entries(sections).map(([name, list]) => `${JSON.stringify(name)}: ${lines(list)}`);
  writeFileSync(file, `{"notice": ${JSON.stringify(notice)},\n${all.join(',\n')}}\n`);
  for (const [name, list] of Object.entries(sections)) console.log(name, list.length);
}

try {
  if (first === 'calls') {
    const { status } = spawnSync(process.execPath, [join(root, 'scripts/conform/calls.mjs'), resolve(rest[1]), resolve(rest[0])], { stdio: 'inherit' });
    process.exitCode = status;
  } else if (first === 'many') {
    const [group, count, seed, out] = rest, { code, many } = await load(group);
    write(resolve(out), await many(code, +count, numbers(+seed)));
  } else for (const group of first ? [first, ...rest] : Object.keys(groups)) {
    const { systems = [undefined] } = require(`./conform/${group}.cjs`), sections = {}, own = process.platform;
    for (const system of systems) {
      const { code, examples } = await load(group, system);
      for (const [name, list] of Object.entries(await examples(code))) if (list.length) sections[name] = list;
      Object.defineProperty(process, 'platform', { value: own });
    }
    write(join(root, groups[group]), sections);
  }
} finally {
  rmSync(temp, { recursive: true, force: true });
}
