// Load declarative extension snippets without activating any extension code.
import { constants } from 'node:fs';
import { lstat, open, realpath } from 'node:fs/promises';
import { basename, isAbsolute, join, relative } from 'node:path';
import { match } from 'vs/base/common/glob.js';
import { parse } from 'vs/base/common/json.js';

const FILE_LIMIT = 2 * 1024 * 1024;
const TOTAL_LIMIT = 16 * 1024 * 1024;
const isObject = value => value !== null && typeof value === 'object' && !Array.isArray(value);
const valid = (value, limit) => typeof value === 'string' && value.isWellFormed() &&
  !value.includes('\0') && Buffer.byteLength(value) <= limit;

function contributions(extensions) {
  const files = new Map();
  let declarations = 0;
  for (const ext of extensions) {
    const entries = ext?.contributes?.snippets;
    const location = ext?.extensionLocation;
    if (location?.authority || (location?.scheme && location.scheme !== 'file')) continue;
    const root = location?.fsPath;
    if (!Array.isArray(entries) || !valid(root, 4096) || !isAbsolute(root)) continue;
    const source = [ext.displayName, ext.name, ext.identifier?.value].find(s => valid(s, 512) && s.trim());
    if (!source) continue;
    for (const entry of entries) {
      if (++declarations > 4096) return files;
      if (!valid(entry?.path, 4096) || !entry.path.trim() || /^[\\/]|:/.test(entry.path)) continue;
      const parts = entry.path.split(/[\\/]/).filter(part => part && part !== '.');
      if (!parts.length || parts.length > 32 || parts.includes('..')) continue;
      if (entry.language !== undefined && !valid(entry.language, 128)) continue;
      const language = entry.language?.trim();
      if (!language && !entry.path.endsWith('.code-snippets')) continue;
      const path = join(root, ...parts);
      // Multiple language declarations can share a single file and read promise.
      if (!files.has(path)) {
        if (files.size >= 256) continue;
        files.set(path, { root, parts, path, source, languages: new Set() });
      }
      const file = files.get(path);
      if (language) file.languages.add(language);
      else file.global = true;
    }
  }
  return files;
}

async function read(file, budget) {
  // setup() supplies canonical extension roots. Refuse links at every level,
  // and verify the opened handle still denotes the checked regular file.
  let dir = file.root;
  for (const part of file.parts.slice(0, -1)) {
    dir = join(dir, part);
    if (!(await lstat(dir)).isDirectory()) return;
  }
  const meta = await lstat(file.path);
  if (!meta.isFile() || !meta.size || meta.size > FILE_LIMIT || meta.size > budget.input) return;
  const handle = await open(file.path, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    const { dev, ino, size } = await handle.stat();
    // Windows realpath can return an uppercase drive even for a lowercase URI.fsPath.
    if (meta.dev !== dev || meta.ino !== ino || meta.size !== size || relative(file.path, await realpath(file.path))) return;
    if (size > budget.input) return;
    budget.input -= size;
    const buffer = Buffer.alloc(size);
    let offset = 0;
    while (offset < size) {
      const { bytesRead } = await handle.read(buffer, offset, size - offset, offset);
      if (!bytesRead) return;
      offset += bytesRead;
    }
    if ((await handle.stat()).size !== size) return;
    return new TextDecoder('utf-8', { fatal: true }).decode(buffer);
  } finally {
    await handle.close();
  }
}

function lines(value) {
  if (!Array.isArray(value)) return value;
  if (value.every(line => typeof line === 'string')) return value.join('\n');
}

function* templates(data) {
  for (const [name, entry] of Object.entries(data)) {
    if (!isObject(entry)) continue;
    if (Object.hasOwn(entry, 'body')) yield [name, entry];
    // Code - OSS also accepts legacy files with one level of named groups.
    else yield* Object.entries(entry);
  }
}

function patterns(value) {
  if (value === undefined) return [];
  const list = Array.isArray(value) ? value : [value];
  if (list.length <= 64 && list.every(item => valid(item, 1024))) return list.filter(Boolean);
}

async function load(file, budget) {
  const content = await read(file, budget);
  if (!content) return [];
  const errors = [];
  const data = parse(content, errors, { allowTrailingComma: true });
  if (errors.length || !isObject(data)) return [];
  const items = [];
  for (const [name, entry] of templates(data)) {
    if (!budget.count) break;
    if (!valid(name, 512) || !name.trim() || !isObject(entry)) continue;
    const body = lines(entry.body);
    const description = lines(entry.description ?? '');
    if (!valid(body, 64 * 1024) || !body || !valid(description, 4096)) continue;
    // A manifest language overrides individual template scopes. In a global
    // .code-snippets file an absent or empty scope includes every language.
    if (file.global && entry.scope !== undefined && !valid(entry.scope, 2048)) continue;
    const scopes = file.global ? (entry.scope ?? '').split(',').map(s => s.trim()).filter(Boolean) : [];
    const include = patterns(entry.include), exclude = patterns(entry.exclude);
    if (!include || !exclude) continue;
    const prefixes = Array.isArray(entry.prefix) ? entry.prefix : [entry.prefix === undefined ? '' : entry.prefix];
    if (prefixes.length > 32) continue;
    const baseSize = Buffer.byteLength(name) + Buffer.byteLength(body) +
      Buffer.byteLength(description) + Buffer.byteLength(file.source);
    for (const prefix of new Set(prefixes)) {
      if (!valid(prefix, 256) || /[\r\n]/.test(prefix)) continue;
      // Bound expanded entries too. Repeated prefixes can multiply a large body.
      const size = baseSize + Buffer.byteLength(prefix);
      if (!budget.count || size > budget.output) continue;
      budget.output -= size;
      budget.count--;
      items.push({ scopes, include, exclude, snippet: { name, prefix, body, description, source: file.source } });
    }
  }
  return items;
}

function matches(scopes, language) {
  for (const scope of scopes) {
    if (language === scope || language.startsWith(scope + '.')) return true;
  }
  return false;
}

export function createSnippetFiles(extensions) {
  const files = contributions(extensions);
  const budget = { input: TOTAL_LIMIT, output: TOTAL_LIMIT, count: 10_000 };
  return async (languageId, path = '') => {
    if (!valid(languageId, 128) || !languageId) return [];
    const filename = basename(path);
    const matchesFile = pattern => match(pattern, pattern.includes('/') ? path : filename, { ignoreCase: true });
    const result = [];
    for (const file of files.values()) {
      if (!file.global && !matches(file.languages, languageId)) continue;
      // A missing, malformed or inaccessible contribution affects only its own file.
      file.loaded ??= load(file, budget).catch(() => []);
      for (const { scopes, include, exclude, snippet } of await file.loaded) {
        if (scopes.length && !matches(scopes, languageId)) continue;
        if (exclude.some(matchesFile) || (include.length && !include.some(matchesFile))) continue;
        result.push({ ...snippet });
      }
    }
    return result.sort((a, b) => a.source.localeCompare(b.source) || a.name.localeCompare(b.name));
  };
}
