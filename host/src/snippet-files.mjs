// Load the snippets of extensions, without activating any of their code, and
// those of the user and the workspace.
import { readContribution } from './contribution-file.mjs';
import { isAbsolute, join } from 'node:path';
import { match } from 'vs/base/common/glob.js';
import { parse } from 'vs/base/common/json.js';
import { SnippetSource } from 'vs/workbench/contrib/snippets/browser/snippetsFile.js';
import { createOwnSnippets } from './own-snippets.mjs';
import { isAddress } from './remote/authorities.mjs';
import { withFields } from './snippet-fields.mjs';
import { resourceOf } from './texts.mjs';

const TOTAL_LIMIT = 16 * 1024 * 1024;
const allowance = () => ({ input: TOTAL_LIMIT, output: TOTAL_LIMIT, count: 10_000 });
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
        const id = [ext.identifier?.value ?? ext.name, ...parts].join('/');
        files.set(path, { id, root, parts, path, source, languages: new Set() });
      }
      const file = files.get(path);
      if (language) file.languages.add(language);
      else file.global = true;
    }
  }
  return files;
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
  const content = await (file.read?.() ?? readContribution(file, budget));
  if (!content) return [];
  const errors = [];
  const data = parse(content, errors, { allowTrailingComma: true });
  // What can be read of an own file still works while the rest is written.
  if ((errors.length && !file.kind) || !isObject(data)) return [];
  return collect(file, data, budget);
}

function collect(file, data, budget) {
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
    const code = withFields(body);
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
      items.push({ scopes, include, exclude, snippet: { id: file.id + '/' + name, name, prefix, body, description, source: file.source,
        ...(code !== body && { code }),
        ...(file.kind && { kind: file.kind }), ...(entry.isFileTemplate && { isFileTemplate: true }) } });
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

const order = (a, b) => a < b ? -1 : a > b ? 1 : 0;
const rank = ({ kind = SnippetSource.Extension }) => kind;

/**
 * Finds the snippets for a language. `own` names the folder of the user's
 * snippets and the folders of the workspace. `bundled` has those of VS Code.
 * `memory` knows those that somebody hid, and those used last.
 */
export function createSnippetFiles(extensions, own, bundled = [], memory) {
  const contributed = [...bundled.map(item => ({ ...item, id: item.source + '/' + item.languages, languages: new Set(item.languages) })),
    ...contributions(extensions).values()];
  let budget = allowance();
  const ownFiles = own && createOwnSnippets(own, file => load(file, allowance()));

  // The snippets that fit a file, of all languages or those that `accepts`.
  async function find(path, accepts, visit, { all = false, recent = true } = {}) {
    const { hidden, used } = memory?.read() ?? { hidden: [], used: [] };
    const place = isAddress(path) ? resourceOf(path).path : path, filename = place.split(/[\\/]/).at(-1);
    const matchesFile = pattern => match(pattern, pattern.includes('/') ? place : filename, { ignoreCase: true });
    const result = [];
    for (const file of [...await ownFiles?.() ?? [], ...contributed]) {
      if (!file.global && !accepts(file.languages)) continue;
      // A missing, malformed or inaccessible contribution affects only its own file.
      file.loaded ??= file.snippets ? collect(file, file.snippets, allowance()) : load(file, budget).catch(() => []);
      for (const { scopes, include, exclude, snippet } of await file.loaded) {
        if (scopes.length && !accepts(scopes)) continue;
        if (exclude.some(matchesFile) || (include.length && !include.some(matchesFile))) continue;
        const isHidden = hidden.includes(snippet.id);
        if (isHidden && !all) continue;
        result.push(...visit(isHidden ? { ...snippet, hidden: true } : snippet, file.global ? scopes : [...file.languages]));
      }
    }
    const last = ({ id }) => recent ? used.indexOf(id) : -1;
    return result.sort((a, b) => last(b) - last(a) || rank(a) - rank(b) || order(a.source, b.source) || order(a.name, b.name));
  }

  // Those used last come first. `all` also asks for hidden ones.
  async function get(languageId, path = '', { all } = {}) {
    if (!valid(languageId, 128) || !languageId) return [];
    return find(path, languages => matches(languages, languageId), snippet => [{ ...snippet }], { all });
  }
  /** Those of extensions that came later. */
  get.add = list => {
    contributed.push(...contributions(list).values());
    budget = allowance();
  };
  get.hide = (id, on) => memory?.hide(id, on);
  get.use = id => memory?.use(id);
  // What a file can start with, once for each language of a snippet.
  get.templates = async (path = '') => {
    const all = await find(path, () => true, (snippet, languages) => !snippet.isFileTemplate ? []
      : (languages.length ? languages : ['']).map(language => ({ ...snippet, language })), { recent: false });
    return all.sort((a, b) => order(a.language, b.language));
  };
  return get;
}
