// The languages that Code OSS ships: names, files, comments, snippets and
// usual settings. Run `npm run languages --prefix host` after changing the
// pinned release. Colors come from build-textmate.mjs, and brackets with
// indentation from language-rules.mjs.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import typescript from 'typescript';
import { archive, root } from './code-oss.mjs';

const target = name => join(import.meta.dirname, 'src', name + '.json');
export const files = { languages: target('languages'), comments: target('comment-syntax'),
  snippets: target('language-snippets'), defaults: target('language-defaults') };

// Code OSS registers plain text in its code instead of a file.
const plaintext = { id: 'plaintext', aliases: ['Plain Text', 'text'], extensions: ['.txt'] };
// Languages that this editor knows without an extension.
const own = [
  { id: 'haml', aliases: ['Haml'], extensions: ['.haml'], comments: {} },
  { id: 'kotlin', aliases: ['Kotlin'], extensions: [], comments: { line: '//', block: ['/*', '*/'] } },
  { id: 'markdown', extensions: ['.mdx'] },
  { id: 'sass', aliases: ['Sass'], extensions: ['.sass'], comments: { line: '//', block: ['/*', '*/'] } },
  { id: 'slim', aliases: ['Slim'], extensions: ['.slim'] },
  { id: 'snippets', filenamePatterns: ['**/.code-gpui/snippets/*.json', '**/.code-gpui/profiles/*/snippets/*.json'] },
  { id: 'stylus', aliases: ['Stylus'], extensions: ['.styl', '.stylus'], comments: { line: '//', block: ['/*', '*/'] } },
  { id: 'toml', aliases: ['TOML'], extensions: ['.toml'], comments: { line: '#' } },
];

/** Unpack files of the archive whose names match, and read them. */
export async function unpack(pattern, use) {
  // A relative path keeps GNU tar from reading a drive letter as a host name.
  const cwd = import.meta.dirname, cache = relative(cwd, mkdtempSync(join(cwd, '.cache/languages-'))).replaceAll('\\', '/');
  try {
    const names = execFileSync('tar', ['tzf', archive], { cwd, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 })
      .split(/\r?\n/).filter(name => pattern.test(name));
    execFileSync('tar', ['xzf', archive, '-C', cache, ...names], { cwd });
    return await use(join(cwd, cache, root, 'extensions'));
  } finally { rmSync(join(cwd, cache), { recursive: true, force: true }); }
}

function commentSyntax({ comments = {} }) {
  const { lineComment, blockComment } = comments;
  const line = typeof lineComment === 'object' ? lineComment : { comment: lineComment };
  return { ...line?.comment && { line: line.comment }, ...line?.noIndent && { noIndent: true }, ...blockComment && { block: blockComment } };
}

export async function bundled() {
  // Chat is out of scope, and extensions for tests aren't part of a release.
  const pattern = /^[^/]+\/extensions\/(?!prompt-basics|copilot|vscode-)[^/]+\/(?:package(?:\.nls)?\.json|(?:languages\/)?[^/]*language-configuration\.json|snippets\/[^/]+\.code-snippets)$/;
  return unpack(pattern, dir => {
    const languages = new Map([[plaintext.id, structuredClone(plaintext)]]);
    const comments = {}, defaults = {}, snippets = [];
    // These files allow comments and trailing commas.
    const read = path => {
      const { config, error } = typescript.parseConfigFileTextToJson(path, readFileSync(path, 'utf8'));
      if (error) throw new Error(`Could not read ${path}`);
      return config;
    };
    const add = ({ id, aliases, ...rest }) => {
      const item = languages.get(id) ?? { id };
      languages.set(id, item);
      if (aliases && !item.aliases?.length) item.aliases = aliases;
      if (rest.firstLine) item.firstLine = rest.firstLine;
      for (const key of ['extensions', 'filenames', 'filenamePatterns', 'mimetypes']) {
        const known = item[key] ?? [], more = rest[key] ?? [];
        // The main definition has a configuration, and names the usual ending.
        const all = key === 'extensions' && rest.configuration ? [...more, ...known] : [...known, ...more];
        if (all.length) item[key] = [...new Set(all)];
      }
    };
    for (const name of readdirSync(dir).sort()) {
      const manifest = read(join(dir, name, 'package.json')), { contributes = {} } = manifest;
      for (const language of contributes.languages ?? []) {
        add(language);
        const syntax = language.configuration && commentSyntax(read(join(dir, name, language.configuration)));
        if (syntax && Object.keys(syntax).length) comments[language.id] = syntax;
      }
      for (const [key, value] of Object.entries(contributes.configurationDefaults ?? {})) {
        if (key.startsWith('[')) Object.assign(defaults[key] ??= {}, value);
      }
      for (const { language } of contributes.grammars ?? []) {
        if (languages.has(language)) languages.get(language).grammar = true;
      }
      const nls = contributes.snippets && read(join(dir, name, 'package.nls.json'));
      const files = new Map();
      for (const { language, path } of contributes.snippets ?? []) files.set(path, [...files.get(path) ?? [], language]);
      for (const [path, ids] of files) {
        const items = Object.entries(read(join(dir, name, path)));
        snippets.push({ source: nls.displayName, languages: ids, snippets: Object.fromEntries(items) });
      }
    }
    for (const { comments: syntax, ...language } of own) {
      add(language);
      if (syntax && Object.keys(syntax).length) comments[language.id] ??= syntax;
    }
    check(languages.values());
    const sorted = object => Object.fromEntries(Object.entries(object).sort(([a], [b]) => a < b ? -1 : 1));
    return { languages: [...languages.values()], comments: sorted(comments), snippets, defaults: sorted(defaults) };
  });
}

// The last one of two languages for the same files would win. Here is none.
function check(languages) {
  for (const key of ['extensions', 'filenames', 'filenamePatterns']) {
    const seen = new Map();
    for (const language of languages) {
      for (const name of language[key] ?? []) {
        const lower = name.toLowerCase();
        if ((seen.get(lower) ?? language.id) !== language.id) {
          throw new Error(`Both ${seen.get(lower)} and ${language.id} have ${name}`);
        }
        seen.set(lower, language.id);
      }
    }
  }
}

const rows = items => '[\n' + items.map(item => '  ' + JSON.stringify(item)).join(',\n') + '\n]\n';
const entries = object => '{\n' + Object.entries(object).map(([key, value]) =>
  '  ' + JSON.stringify(key) + ': ' + JSON.stringify(value)).join(',\n') + '\n}\n';
export function text({ languages, comments, snippets, defaults }) {
  return { languages: rows(languages), comments: entries(comments), snippets: rows(snippets), defaults: entries(defaults) };
}

if (process.argv[1] === import.meta.filename) {
  for (const [key, content] of Object.entries(text(await bundled()))) writeFileSync(files[key], content);
}
