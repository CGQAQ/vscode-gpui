// Bundle the editing rules of the languages that Code OSS ships, so they work
// before an extension host starts. Run `npm run rules --prefix host` after
// changing the pinned release. The second file lets Rust check its pattern
// matcher against JavaScript for every pattern in the first.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import typescript from 'typescript';
import { archive, root } from './code-oss.mjs';
import { languageRules } from './src/language-rules.mjs';

export const rulesFile = join(import.meta.dirname, 'src/language-rules.json');
export const casesFile = join(import.meta.dirname, '../src/pattern/cases.json');
// Code OSS registers plain text in its code instead of a file.
const plaintext = {
  brackets: [['(', ')'], ['[', ']'], ['{', '}']],
  surround: [['{', '}'], ['[', ']'], ['(', ')'], ['<', '>'], ['"', '"'], ["'", "'"], ['`', '`']],
};
const samples = [
  '', ' ', '\t', 'x', '{', '}', '  }', '});', ']', '  ],', '(', ')', ') {', 'if (a) {', '  if (a)', 'if a then', 'if a:', 'else', '  else', 'else {',
  '} else {', '} else if (b) {', 'elif x:', 'elsif x', 'end', '  end', 'end;', 'endif', 'endfunction', 'while (x)', 'while x do', 'for (;;)', 'for i in x:',
  'do', 'loop {', 'begin', '  begin # x', 'case 1:', 'case a: b', '  default:', 'switch (x) {', 'when 1', 'match x {', 'def f(a):', 'def f a', 'def f(a,',
  'function f() {', 'function f()', 'local function f()', 'fn main() {', 'let x = (a', 'let x = [1,', 'const f = () =>', 'x = {', "x = '{'", 'return', '  return x',
  'pass', '  pass', 'break', 'continue;', 'raise X', 'try:', 'try {', 'except E as e:', 'catch (e) {', 'finally:', 'class A:', 'class A {', 'class A < B', 'struct A',
  'module M', '/**', '/** a', '  /** a */', ' * a', '  * a', ' *', ' */', '  */', ' *-----*/', '/* a', '// a', '  // a b', 'x // a', '# a', '  # a', '-- a', ';; a', '<!-- a', '-->',
  '<div>', '<div', '</div>', '<br>', '<br/>', '  <li class="a">x', '</li>', '<p>a</p>', '<?php', '- a', '  - a: b', '* a', '1. a', '> a', 'a: b', 'a:', '"a": {', '"a": [', '#region', '#endregion',
  '//#region x', '\\begin{a}', '\\end{a}', '\\item a', 'Sub A()', 'End Sub', 'If a Then', 'Next', '@if (a)', '@{', '%{', '#{a}', 'a { |b|', 'a do |b|', 'é ü', '😀 {', 'x'.repeat(200) + ' {',
];

export function bundled() {
  // A relative path keeps GNU tar from reading a drive letter as a host name.
  const cwd = import.meta.dirname, cache = relative(cwd, mkdtempSync(join(cwd, '.cache/languages-'))).replaceAll('\\', '/');
  const dir = join(cwd, cache);
  try {
    const names = execFileSync('tar', ['tzf', archive], { cwd, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 }).split(/\r?\n/)
      // Chat prompt files are out of scope.
      .filter(name => /^[^/]+\/extensions\/(?!prompt-basics\/)[^/]+\/((?:languages\/)?[^/]*language-configuration|package)\.json$/.test(name));
    execFileSync('tar', ['xzf', archive, '-C', cache, ...names], { cwd });
    const extensions = join(dir, root, 'extensions'), rules = { plaintext };
    // These files allow comments and trailing commas.
    const read = path => {
      const { config, error } = typescript.parseConfigFileTextToJson(path, readFileSync(path, 'utf8'));
      if (error) throw new Error(`Could not read ${path}`);
      return config;
    };
    for (const name of readdirSync(extensions).sort()) {
      const manifest = read(join(extensions, name, 'package.json'));
      for (const { id, configuration } of manifest.contributes?.languages ?? []) {
        if (!configuration) continue;
        const data = read(join(extensions, name, configuration));
        const next = languageRules(data);
        if (Array.isArray(data.brackets)) (rules[id] ??= {}).brackets = data.brackets;
        if (next) Object.assign(rules[id] ??= {}, next);
      }
    }
    return Object.fromEntries(Object.entries(rules).sort(([a], [b]) => a < b ? -1 : 1));
  } finally { rmSync(dir, { recursive: true, force: true }); }
}

export function cases(rules) {
  const patterns = new Map();
  const add = value => { if (value) patterns.set(JSON.stringify(value), value); };
  for (const { indent, enter } of Object.values(rules)) {
    Object.values(indent ?? {}).forEach(add);
    for (const { before, after, previous } of enter ?? []) [before, after, previous].forEach(add);
  }
  for (const value of [
    '(a|ab)(c|bcd)(d*)$', '^(?:(\\w)\\1)+$', '(?<q>["\']).*\\k<q>', '(?<![\\w.])if\\b', '(?<=\\bcase\\s)\\d', '^[^\\]{}]*$', 'a{2,3}?b|x{1}|[\\d-]{2,}',
    '\\u0041|\\x61|\\u00e9', '^\\s*$', '[\\s\\S]+?\\)', '(a*)*$', '(?:)', '[^]', '\\bend\\b(?!;)', '^.{0,3}$', ['^(IF|end)\\b', 'i'], ['^.$', 's'], ['^\\p{L}+', 'u'], ['^b$', 'm'],
  ]) add(value);
  return {
    samples,
    patterns: [...patterns.values()].map(value => {
      const regex = Array.isArray(value) ? new RegExp(...value) : new RegExp(value);
      return [value, samples.map(text => regex.test(text) ? '1' : '0').join('')];
    }),
  };
}

const lines = value => '{\n' + Object.entries(value).map(([key, item]) => '  ' + JSON.stringify(key) + ': ' + JSON.stringify(item)).join(',\n') + '\n}\n';
export const text = rules => ({
  rules: lines(rules),
  cases: `{"samples": ${JSON.stringify(samples)},\n"patterns": [\n${cases(rules).patterns.map(item => JSON.stringify(item)).join(',\n')}\n]}\n`,
});

if (process.argv[1] === import.meta.filename) {
  const files = text(bundled());
  writeFileSync(rulesFile, files.rules);
  writeFileSync(casesFile, files.cases);
}
