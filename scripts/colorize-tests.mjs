// Gives the samples that VS Code has for its grammars to the app, and compares
// scopes and colors with those of VS Code. Samples and results come from the
// pinned archive of Code - OSS, nothing is downloaded.
import { cp, mkdir, mkdtemp, readFile, readdir, realpath, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { root as source, source as sources } from '../host/code-oss.mjs';
import { unpack } from '../host/unpack.mjs';
import { isolated } from './desktop-checks.mjs';

const root = resolve(import.meta.dirname, '..');
const own = join(import.meta.dirname, 'colorize-tests/expected.json');
const usage = `node scripts/colorize-tests.mjs [FILES] [--binary FILE] [--differences] [--save]
Build with cargo build --features smoke and build host/dist first.
FILES is a regular expression for the names of samples, for example "\\.ts$".
--differences lists what has another color than in VS Code, the most frequent first.
--save writes how much has the same color to scripts/colorize-tests/expected.json.
Without it, the script ends with an error if something differs from that file.
The colors of every sample are in target/colorize-tests.`;

// The names of the themes in the results, and here.
const themes = {
  dark_plus: 'Dark+', light_plus: 'Light+', dark_vs: 'Visual Studio Dark', light_vs: 'Visual Studio Light',
  hc_black: 'Default High Contrast', hc_light: 'Default High Contrast Light',
  dark_modern: 'Dark Modern', light_modern: 'Light Modern', '2026-dark': 'Dark 2026', '2026-light': 'Light 2026',
};

export const lines = text => text.split(/\r\n?|\n/);

/** The scopes of each token in the form of the stored results. */
export function tokens(text, rows) {
  const all = lines(text);
  return rows.flatMap((row, i) => {
    const line = [];
    let at = 0;
    for (const [end, scopes] of row) {
      const [c, t] = [all[i].slice(at, end), scopes.join(' ')];
      at = end;
      if (c && line.at(-1)?.t === t) line.at(-1).c += c;
      else if (c) line.push({ c, t });
    }
    return line;
  });
}

const near = (a, b) => [1, 3, 5].every(at => Math.abs(parseInt(a.slice(at, at + 2), 16) - parseInt(b.slice(at, at + 2), 16)) < 2);

/** Every visible character whose color differs, in groups by token and theme. */
export function compare(text, wanted, themesFound, names = []) {
  const all = lines(text), roles = [];
  for (const [length, name] of names) for (let i = 0; i < length; i++) roles.push(name);
  const groups = new Map();
  let visible = 0, equal = 0;
  for (const [key, id] of Object.entries(themes)) {
    const found = themesFound[id].lines.map(line => line.flatMap(([length, color]) => Array(length).fill(color)));
    let row = 0, column = 0, before = 0;
    for (const { c, t, r } of wanted) {
      while (column === all[row]?.length) [row, column, before] = [row + 1, 0, before + all[row].length + 1];
      if (!all[row]?.startsWith(c, column)) throw new Error(`Line ${row + 1} differs from the stored text`);
      const color = r[key].slice(r[key].lastIndexOf('#')).toLowerCase();
      for (let i = 0; i < c.length; i++) {
        if (/\s/.test(c[i])) continue;
        visible++;
        if (near(found[row][column + i], color)) { equal++; continue; }
        const name = roles[before + column + i] ?? '';
        const id = JSON.stringify([t, name]);
        const group = groups.get(id) ?? { scopes: t, name, count: 0, text: c.trim(), line: row + 1, colors: {} };
        groups.set(id, group);
        group.count++;
        group.colors[key] ??= [color, found[row][column + i]];
      }
      column += c.length;
    }
  }
  return { visible, equal, groups: [...groups.values()].sort((a, b) => b.count - a.count) };
}

/** How many visible characters of a sample have the color, in percent. */
const share = ({ visible, equal }) => Math.round(1000 * equal / visible) / 10;

/** What differs from the stored numbers, as [name, words]. */
export function changes(report, stored) {
  return report.flatMap(row => {
    const now = share(row), before = stored[row.name] ?? 100;
    if (!row.scopes) return [[row.name, 'has other scopes']];
    if (now === before) return [];
    return [[row.name, `has ${now}% of the colors and had ${before}%`]];
  });
}

async function grammars() {
  const host = join(root, 'host');
  process.chdir(host);
  const { build } = await import(pathToFileURL(join(host, 'node_modules/esbuild/lib/main.js')));
  const { buildTextMate } = await import('../host/build-textmate.mjs');
  const outfile = join(host, 'dist/colorize-tests.mjs');
  await build({
    entryPoints: ['src/textmate.mjs'], outfile, bundle: true, platform: 'node', format: 'esm', target: 'node24',
    packages: 'external', alias: { vs: resolve(sources, 'src/vs') }, logLevel: 'error',
    tsconfigRaw: { compilerOptions: { experimentalDecorators: true } },
    define: {
      TEXTMATE_WORKER: JSON.stringify(await readFile('src/textmate-worker.cjs', 'utf8')),
      TEXTMATE_BUILTINS: JSON.stringify(buildTextMate()),
    },
  });
  try { return (await import(pathToFileURL(outfile))).createGrammars([]); } finally { await rm(outfile); }
}

async function main(args) {
  const named = name => {
    const at = args.indexOf(name);
    return at < 0 ? undefined : args.splice(at, 2)[1];
  };
  const target = resolve(root, process.env.CARGO_TARGET_DIR || 'target');
  const binary = resolve(named('--binary') ?? join(target, 'debug', process.platform === 'win32' ? 'code-gpui.exe' : 'code-gpui'));
  const all = args.includes('--differences'), save = args.includes('--save');
  const [files = '.'] = args.filter(arg => !arg.startsWith('--'));
  const results = join(target, 'colorize-tests');
  // Outside of the repository, whose settings would apply to the samples.
  const temp = await mkdtemp(join(await realpath(tmpdir()), 'gpui-colors-'));
  try {
    const path = source + '/extensions/vscode-colorize-tests/test';
    unpack([path], temp);
    const samples = join(temp, 'samples'), names = [];
    await mkdir(samples);
    for (const name of (await readdir(join(temp, path, 'colorize-fixtures'))).sort()) {
      if (!new RegExp(files).test(name)) continue;
      await cp(join(temp, path, 'colorize-fixtures', name), join(samples, name));
      names.push(name);
    }
    if (!names.length) throw new Error('No sample with this name.');
    await writeFile(join(temp, 'options.json'), JSON.stringify({ themes: Object.values(themes) }));
    const result = await isolated(binary, ['--smoke-test'], {
      timeoutMs: 1800000, vars: { CODE_GPUI_COLOR_SAMPLES: temp },
    });
    await mkdir(results, { recursive: true });
    await writeFile(join(results, 'output.txt'), result.stdout + result.stderr);
    const text = await readFile(join(temp, 'colors.json'), 'utf8').catch(() => {
      throw new Error('The app did not color the samples. ' + (result.reason ?? result.stderr.slice(-2000)));
    });
    await writeFile(join(results, 'colors.json'), text);
    const colors = JSON.parse(text), { tokenize } = await grammars(), report = [];
    for (const name of names) {
      const text = await readFile(join(samples, name), 'utf8');
      const stored = join(temp, path, 'colorize-results', name.replace('.', '_') + '.json');
      const wanted = JSON.parse(await readFile(stored, 'utf8')).filter(({ c }) => c);
      const { language, native, themes, names: roles } = colors[name];
      const rows = await tokenize(language, text, undefined, undefined, true);
      const found = rows ? tokens(text, rows) : [];
      const at = wanted.findIndex(({ c, t }, i) => found[i]?.c !== c || found[i]?.t !== t);
      const scopes = at < 0 && found.length === wanted.length;
      report.push({ name, language, native, scopes, ...compare(text, wanted, themes, native && roles || []) });
    }
    await writeFile(join(results, 'report.json'), JSON.stringify(report, null, 1));
    if (all) {
      const groups = report.flatMap(({ language, name, groups }) => groups.map(group => ({ ...group, language, file: name })));
      for (const { language, scopes, name, count, text, file, line, colors } of groups.sort((a, b) => b.count - a.count).slice(0, 200)) {
        const [key, [want, have]] = Object.entries(colors)[0];
        console.log(`${count} ${language} ${JSON.stringify(text)} ${file}:${line}\n    ${scopes}\n    ${name || 'no name'}, ${key} ${want}, here ${have}`);
      }
    }
    const native = report.filter(row => row.native), count = test => report.filter(test).length;
    const sum = key => native.reduce((all, row) => all + row[key], 0);
    console.log(`${count(row => row.scopes)} of ${report.length} samples have the scopes of VS Code, ` +
      `${count(row => row.visible === row.equal)} all of its colors.`);
    if (native.length) {
      console.log(`In the ${native.length} samples that the window colors itself, ${share({ visible: sum('visible'), equal: sum('equal') })}% have the color.`);
    }
    const expected = JSON.parse(await readFile(own, 'utf8'));
    const wrong = changes(report, expected.equal);
    if (save) {
      for (const row of report) {
        if (row.visible === row.equal) delete expected.equal[row.name];
        else expected.equal[row.name] = share(row);
      }
      await writeFile(own, JSON.stringify(expected, null, 2) + '\n');
    } else if (wrong.length) {
      for (const [name, words] of wrong) console.log(`${name} ${words}`);
      process.exitCode = 1;
    } else console.log('As listed in scripts/colorize-tests/expected.json.');
  } finally {
    await rm(temp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  }
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  if (args.includes('--help')) console.log(usage);
  else {
    await main(args);
    // The grammar worker would keep the program.
    process.exit();
  }
}
