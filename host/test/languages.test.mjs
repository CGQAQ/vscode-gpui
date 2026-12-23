import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { bundled, files, text, unpack } from '../language-data.mjs';
import { launch, project } from './helpers.mjs';

const read = path => readFileSync(path, 'utf8').replaceAll('\r\n', '\n');
const json = path => JSON.parse(read(path));
const languages = json(files.languages), comments = json(files.comments), rules = json(resolve('src/language-rules.json'));

test('the bundled languages are those of the pinned Code OSS release', async () => {
  const next = text(await bundled());
  for (const [key, path] of Object.entries(files)) {
    assert.equal(read(path), next[key], key + ': run `npm run languages --prefix host`');
  }
});

// Samples of the tests of Code OSS, with the colors that they expect. A
// language in the first group is colored by Tree-sitter in the window.
const samples = {
  c: 'test.c', cpp: 'test.cpp', css: 'test.css', 'cuda-cpp': 'test.cu', go: 'test.go', html: 'test.html',
  javascript: 'test.js', javascriptreact: 'test.jsx', json: 'test.json', jsonc: 'tsconfig_off.json', markdown: 'test.md',
  python: 'test.py', rust: 'test.rs', shellscript: 'test.sh', snippets: 'test.code-snippets', typescript: 'test.ts',
  typescriptreact: 'test-brackets.tsx', yaml: 'test.yaml',
};
const colored = {
  bat: 'test.bat', bibtex: 'test.bib', clojure: 'test.clj', coffeescript: 'test.coffee', csharp: 'test.cs', dart: 'test.dart',
  diff: 'test.diff', dockerfile: 'Dockerfile', dotenv: 'test.env', fsharp: 'test.fs', 'git-commit': 'COMMIT_EDITMSG',
  'git-rebase': 'git-rebase-todo', groovy: 'test.groovy', handlebars: 'test.handlebars', hlsl: 'test.hlsl', ini: 'test.ini',
  jade: 'test.pug', java: 'basic.java', julia: 'test.jl', latex: 'test.tex', less: 'test.less', log: 'test.log', lua: 'test.lua',
  makefile: 'makefile', 'objective-c': 'test.m', 'objective-cpp': 'test.mm', perl: 'test.pl', php: 'test.php',
  powershell: 'test.ps1', r: 'test.r', raku: 'test.p6', razor: 'test.cshtml', restructuredtext: 'test.rst', ruby: 'test.rb',
  scss: 'test.scss', shaderlab: 'test.shader', sql: 'test.sql', swift: 'test.swift', tex: 'test.sty', vb: 'test.vb', xml: 'test.xml',
};
// Code OSS has no sample of these.
const own = {
  dockercompose: ['compose.yaml', 'services: {}'], jsonl: ['a.jsonl', '{"a": 1}'], ignore: ['.gitignore', '# build\ntarget/'],
  juliamarkdown: ['a.jmd', '# Title'], properties: ['a.properties', '# note\nkey = value'], 'search-result': ['a.code-search', '# Query: a\n\na.txt:\n  1: a'],
  xsl: ['a.xsl', '<xsl:template match="/"/>'],
};
const themes = { 'Dark 2026': '2026-dark', 'Light+': 'light_plus' };

async function colors(h, path, languageId, source) {
  h.send({ type: 'document', path, text: source, languageId, explicitLanguage: true, active: true, dirty: false, version: 1 });
  const lines = source.split('\n'), end = { line: lines.length - 1, character: lines.at(-1).length };
  h.send({ type: 'semanticTokens', path, version: 1, session: 1, start: { line: 0, character: 0 }, end });
  const { legend, data } = await h.next('semanticTokens');
  const rows = [];
  let line = 0, column = 0;
  for (let i = 0; i < data.length; i += 5) {
    line += data[i];
    column = (data[i] ? 0 : column) + data[i + 1];
    const color = legend[data[i + 3]].match(/^@tm\/[\da-f]\/(#[\da-f]{6})(?:ff)?$/i)?.[1];
    if (color) (rows[line] ??= []).push([column, column + data[i + 2], color.toUpperCase()]);
  }
  return rows;
}

test('one real sample of every language has the name, rules and colors of Code OSS', async t => {
  const dir = /\/extensions\/vscode-colorize-tests\/test\/colorize-(?:fixtures|results)\/[^/]+$/;
  await unpack(dir, async root => {
    const tests = join(root, 'vscode-colorize-tests/test');
    const names = readdirSync(join(tests, 'colorize-fixtures'));
    const known = new Set([...Object.keys(samples), ...Object.keys(colored), ...Object.keys(own), 'plaintext', 'toml',
      'haml', 'kotlin', 'sass', 'slim', 'stylus']);
    // Languages without a name are parts of others.
    assert.deepEqual(languages.filter(item => item.aliases?.length && !known.has(item.id)).map(item => item.id), []);
    for (const [theme, column] of Object.entries(themes)) {
      const p = project(t);
      const env = { CODE_GPUI_COLOR_THEME: JSON.stringify([theme, theme.startsWith('Light') ? 'light' : 'dark']) };
      const h = await launch(t, { ...p, env });
      const failures = [];
      for (const [id, name] of Object.entries({ ...samples, ...colored })) {
        assert.ok(names.includes(name), name);
        const source = read(join(tests, 'colorize-fixtures', name));
        const rows = await colors(h, join(p.root, name), id, source);
        if (samples[id]) {
          assert.deepEqual(rows, [], id);
          continue;
        }
        const result = json(join(tests, 'colorize-results', name.replace(/\.(?=[^.]*$)/, '_') + '.json'));
        const lines = source.split('\n');
        let line = 0, at = 0, wrong = 0, count = 0;
        for (const { c, t: scopes, r } of result) {
          while (at >= lines[line].length) { line++; at = 0; }
          assert.equal(lines[line].slice(at, at + c.length), c, `${name}:${line + 1}`);
          const [rule, color] = r[column].split(': ');
          const shown = rows[line]?.find(([start, end]) => start <= at && at < end)?.[2];
          if (c.trim() && (rule.startsWith('default') ? undefined : color.toUpperCase()) !== shown) {
            if (!wrong++) failures.push(`${theme} ${name}:${line + 1}:${at + 1} ${JSON.stringify(c)} ${scopes} ${r[column]} but ${shown}`);
          }
          count++;
          at += c.length;
        }
        if (wrong) failures.push(`  ${wrong} of ${count}`);
      }
      assert.deepEqual(failures, []);
      for (const [id, [name, source]] of Object.entries(own)) {
        const rows = await colors(h, join(p.root, name), id, source);
        // The first two are colored by Tree-sitter, and the third has no grammar.
        assert.equal(rows.length > 0, !['dockercompose', 'jsonl', 'juliamarkdown'].includes(id), id);
      }
      await h.stop();
    }
  });
});

test('languages of Code OSS have comments and brackets', () => {
  const without = (table, ids) => assert.deepEqual(languages.filter(({ id, aliases }) =>
    aliases?.length && !Object.hasOwn(table, id)).map(({ id }) => id).sort(), ids);
  without(comments, ['bibtex', 'haml', 'juliamarkdown', 'log', 'plaintext', 'search-result', 'slim']);
  without(rules, ['bibtex', 'haml', 'juliamarkdown', 'kotlin', 'log', 'sass', 'search-result', 'slim', 'stylus', 'toml']);
});
