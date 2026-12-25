// What functions of VS Code return in its own unit tests.
// calls.mjs OUT FILE.json   {"modules": {"base/common/glob.ts": ["match"]}, "tests": ["base/test/common/glob.test.ts"]}
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';
import { tmpdir } from 'node:os';
const [out, plan] = process.argv.slice(2);
const here = import.meta.dirname, host = process.env.HOST ?? resolve(here, '../../host');
const require = createRequire(resolve(host, 'package.json'));
const { build } = require('esbuild');
const name = existsSync(resolve(host, '.cache')) && readdirSync(resolve(host, '.cache')).find(name => /^microsoft-vscode-\w+$/.test(name));
if (!name) throw Error('Run "npm run build" in host first.');
const source = resolve(host, '.cache', name, 'src/vs');
const { modules, tests } = JSON.parse(readFileSync(plan, 'utf8'));
const watched = new Map(Object.entries(modules).map(([path, names]) => [resolve(source, path), { path, names }]));
const load = path => `require(${JSON.stringify(resolve(source, path))})`;
const temp = mkdtempSync(join(tmpdir(), 'calls-'));
try {
  const bundle = join(temp, 'tests.cjs');
  await build({
    stdin: { contents: tests.map(t => `globalThis.testFile = ${JSON.stringify(t)}; ${load(t)};`).join('\n'), resolveDir: here, loader: 'js' },
    outfile: bundle, bundle: true, format: 'cjs', platform: 'node', target: 'node24', logLevel: 'error', define: { 'import.meta.url': '""' }, sourcemap: 'inline',
    tsconfigRaw: { compilerOptions: { experimentalDecorators: true, useDefineForClassFields: false } },
    loader: { '.css': 'empty', '.svg': 'empty', '.ttf': 'empty' }, packages: 'external', alias: { sinon: resolve(here, 'sinon.cjs') },
    plugins: [{ name: 'record', setup(build) {
      build.onResolve({ filter: /\?own$/ }, ({ path }) => ({ path: path.slice(0, -4), suffix: '?own' }));
      build.onLoad({ filter: /\.ts$/ }, ({ path, suffix }) => {
        const found = suffix ? undefined : watched.get(resolve(path));
        if (!found) return;
        const own = JSON.stringify(path + '?own');
        return { loader: 'js', contents: `export * from ${own}; import * as own from ${own};\n` + found.names
          .map(f => `export function ${f}(...args) { return globalThis.recordCall(${JSON.stringify(found.path)}, ${JSON.stringify(f)}, args, () => own.${f}(...args)); }`).join('\n') };
      });
    } }],
  });
  process.env.NODE_PATH = resolve(host, 'node_modules');
  createRequire(import.meta.url)('node:module').Module._initPaths();
  const calls = [];
  let test, depth = 0;
  const plain = value => { try { return JSON.parse(JSON.stringify(value, (_, x) => typeof x === 'function' ? '$function' : x instanceof RegExp ? { $regex: String(x) } : x === undefined ? null : x)); } catch { return '$other'; } };
  globalThis.recordCall = (module, f, args, run) => {
    if (depth++) try { return run(); } finally { depth--; }
    const given = plain(args);
    try { const result = run(); calls.push({ test, f, args: given, result: plain(result) }); return result; } finally { depth--; }
  };
  const { count, failed } = await createRequire(import.meta.url)('./mocha.cjs')(bundle, async (t, run) => { test = t.name; await run(); });
  console.log(`${count} tests, ${failed.length} failed, ${calls.length} calls`);
  for (const [file, name, error] of failed.slice(0, 8)) console.log(' ', file, name, String(error?.stack ?? error).slice(0, 300));
  writeFileSync(out, JSON.stringify(calls));
  process.exitCode = 0;
} finally { rmSync(temp, { recursive: true, force: true }); }
process.exit();
