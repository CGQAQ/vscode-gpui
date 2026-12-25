// What VS Code's searches need of ripgrep, for the server of tests. It knows
// their options and prints the same lines.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { parse } from 'vs/base/common/glob.js';
import { IgnoreFile } from 'vs/workbench/services/search/common/ignoreFile.js';

const withValue = new Set(['-g', '--threads', '--max-filesize', '--encoding', '--engine', '--regexp', '--before-context', '--after-context']);
const options = new Map(), globs = [], rest = [];
for (let args = process.argv.slice(2), i = 0; i < args.length; i++) {
  if (args[i] === '--') {
    rest.push(...args.slice(i + 1));
    break;
  }
  if (args[i] === '-g') globs.push(args[++i]);
  else options.set(args[i], withValue.has(args[i]) ? args[++i] : true);
}
const ignoreCase = options.has('--glob-case-insensitive');

function rule(text) {
  const excludes = text.startsWith('!'), pattern = text.slice(Number(excludes)).replace(/^\//, ''), onlyFolders = pattern.endsWith('/');
  const match = parse(pattern.replace(/\/$/, ''), { ignoreCase }), anywhere = !text.includes('/');
  return { excludes, has: (path, name, folder) => (folder || !onlyFolders) && (match(path) || anywhere && match(name)) };
}
const rules = globs.map(rule), onlySome = rules.some(({ excludes }) => !excludes);

/** The last glob that knows a path decides. */
function isIn(path, name, folder) {
  const known = rules.findLast(one => one.has(path, name, folder));
  return known ? !known.excludes : folder || !onlySome;
}

function* files(folder, prefix, ignore) {
  const entries = readdirSync(folder, { withFileTypes: true }).sort((a, b) => a.name < b.name ? -1 : 1);
  if (!options.has('--no-ignore')) for (const name of ['.gitignore', '.ignore', '.rgignore']) {
    if (entries.some(entry => entry.name === name)) ignore = new IgnoreFile(readFileSync(join(folder, name), 'utf8'), '/' + prefix, ignore, ignoreCase);
  }
  for (const entry of entries) {
    const path = prefix + entry.name, whole = join(folder, entry.name);
    if (entry.isSymbolicLink() && !options.has('--follow')) continue;
    const isFolder = entry.isSymbolicLink() ? statSync(whole).isDirectory() : entry.isDirectory();
    const chosen = rules.some(one => !one.excludes && one.has(path, entry.name, isFolder));
    if (!isIn(path, entry.name, isFolder) || !chosen && ignore && !ignore.isPathIncludedInTraversal('/' + path, isFolder)) continue;
    if (isFolder) yield* files(whole, path + '/', ignore); else yield path;
  }
}

function regex() {
  const source = options.get('--regexp') ?? RegExp.escape(rest[0]);
  const flags = 'gm' + (options.has('--ignore-case') ? 'i' : '');
  try { return new RegExp(source.replace(/\\x\{(\w+)}/g, '\\u{$1}'), flags + 'u'); }
  catch (error) {
    process.stderr.write(`regex parse error:\n    ${source}\nerror: ${error.message}\n`);
    process.exit(2);
  }
}

/** The matches of a text. Without the option for several lines, each line is a text of its own. */
function search(path, text, pattern) {
  const lines = text.split(/(?<=\n)/), starts = [], found = [], print = (type, from, to, matches) => {
    const part = lines.slice(from, to + 1).join(''), at = index => Buffer.byteLength(text.slice(starts[from], index));
    process.stdout.write(JSON.stringify({ type, data: { path: { text: './' + path }, lines: { text: part }, line_number: from + 1, absolute_offset: Buffer.byteLength(text.slice(0, starts[from])),
      submatches: matches.map(([start, end]) => ({ match: { text: text.slice(start, end) }, start: at(start), end: at(end) })) } }) + '\n');
  };
  let start = 0;
  for (const line of lines) {
    starts.push(start);
    start += line.length;
  }
  const lineOf = index => starts.findLastIndex(start => start <= index);
  if (options.has('--multiline')) for (const match of text.matchAll(pattern)) found.push([match.index, match.index + match[0].length]);
  else lines.forEach((line, i) => {
    for (const match of line.replace(/\r?\n$/, '').matchAll(pattern)) found.push([starts[i] + match.index, starts[i] + match.index + match[0].length]);
  });
  const blocks = [];
  for (const [from, to] of found) {
    const first = lineOf(from), last = Math.max(first, lineOf(Math.max(from, to - 1))), block = blocks.at(-1);
    if (block && first <= block.last) {
      block.last = Math.max(block.last, last);
      block.matches.push([from, to]);
    } else blocks.push({ first, last, matches: [[from, to]] });
  }
  const around = Number(options.get('--after-context') ?? 0);
  let next = 0;
  blocks.forEach(({ first, last, matches }, i) => {
    for (let line = Math.max(next, first - around); line < first; line++) print('context', line, line, []);
    print('match', first, last, matches);
    next = last + 1;
    for (const end = Math.min(lines.length, last + 1 + around, blocks[i + 1]?.first ?? Infinity); next < end; next++) print('context', next, next, []);
  });
}

if (options.has('--files')) {
  for (const path of files('.', '')) {
    if (options.has('--quiet')) process.exit(0);
    process.stdout.write(path + '\n');
  }
} else {
  const pattern = regex(), most = Number(options.get('--max-filesize') ?? Infinity);
  const decoder = new TextDecoder(options.get('--encoding') ?? 'utf-8');
  for (const path of files('.', '')) {
    if (statSync(path).size > most) continue;
    const bytes = readFileSync(path);
    if (!bytes.includes(0)) search(path, decoder.decode(bytes), pattern);
  }
}
