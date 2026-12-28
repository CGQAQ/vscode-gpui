// The host resolves language-configuration files once, independently of code
// activation. API registrations then override that language until disposed.
import { join } from 'node:path';
import { parse } from 'vs/base/common/json.js';
import { isDeepStrictEqual } from 'node:util';
import { readContribution } from './contribution-file.mjs';
import { languageRules } from './language-rules.mjs';

const token = value => typeof value === 'string' && value.trim() && value.isWellFormed()
  && !/[\r\n\0]/.test(value) && Buffer.byteLength(value) <= 128;

function comments(data) {
  const line = data?.lineComment;
  const text = typeof line === 'string' ? line : line?.comment;
  const block = data?.blockComment;
  const result = {};
  if (token(text)) {
    result.line = text;
    if (line.noIndent === true) result.noIndent = true;
  }
  if (Array.isArray(block) && block.length === 2 && block.every(token)) result.block = block;
  if (result.line || result.block) return result;
}

function syntax(data) {
  const result = {};
  const style = comments(data?.comments);
  if (style) result.comments = style;
  const rules = languageRules(data);
  if (rules) result.rules = rules;
  const pairs = data?.brackets;
  // Empty lists intentionally disable bracket matching. Do not let one
  // malformed configuration silently disable the previous registration.
  if (Array.isArray(pairs) && pairs.length <= 64 &&
      pairs.every(pair => Array.isArray(pair) && pair.length === 2 && pair.every(token))) {
    result.brackets = pairs;
    result.rules = { ...rules, brackets: pairs };
  }
  if (Object.keys(result).length) return result;
}

// A later configuration replaces only the editing rules that it sets.
const merge = (current, next) => ({
  ...current, ...next, ...next.rules && { rules: { ...current?.rules, ...next.rules } },
});

async function load(root, parts, budget) {
  const text = await readContribution({ root, parts, path: join(root, ...parts) }, budget);
  if (!text) return;
  const errors = [];
  const data = parse(text, errors, { allowTrailingComma: true });
  if (!errors.length) return syntax(data);
}

async function contributions(extensions, declarations = new Map()) {
  const files = new Map();
  const budget = { input: 16 * 1024 * 1024 };
  for (const extension of extensions) {
    const location = extension.extensionLocation;
    if (location?.scheme !== 'file' || location.authority) continue;
    const root = location.fsPath;
    const entries = extension.contributes?.languages;
    if (!Array.isArray(entries)) continue;
    for (const language of entries) {
      const { id, configuration } = language ?? {};
      if (!token(id) || typeof configuration !== 'string' || configuration.length > 4096 ||
          /^[\\/]|[:\0]/.test(configuration)) continue;
      const parts = configuration.split(/[\\/]/).filter(part => part && part !== '.');
      if (!parts.length || parts.length > 32 || parts.includes('..')) continue;
      const key = join(root, ...parts);
      if (!files.has(key)) {
        if (files.size >= 512) continue;
        // A missing, invalid or linked file must not disable other languages.
        files.set(key, await load(root, parts, budget).catch(() => undefined));
      }
      if (files.get(key)) declarations.set(id, merge(declarations.get(id), files.get(key)));
    }
  }
  return declarations;
}

export async function createLanguageSyntax(extensions, languages, send, changed = () => {}) {
  const defaults = await contributions(extensions);
  const current = new Map(defaults);
  const registrations = new Map();

  function update(languageId) {
    let next = { ...defaults.get(languageId) };
    for (const item of registrations.values()) {
      if (item.languageId === languageId) next = merge(next, item.syntax);
    }
    const old = current.get(languageId);
    if (next.comments || next.rules) current.set(languageId, next);
    else current.delete(languageId);
    if (old?.comments !== next.comments) send({ type: 'languageComments', languageId, comments: next.comments });
    if (old?.brackets !== next.brackets) send({ type: 'languageBrackets', languageId, brackets: next.brackets });
    if (!isDeepStrictEqual(old?.rules, next.rules)) send({ type: 'languageRules', languageId, rules: next.rules });
  }
  return {
    /** Languages of extensions that came later, and what they add to others. */
    async add(list) {
      await contributions(list, defaults);
      for (const { contributes } of list) for (const { id } of [contributes?.languages ?? []].flat()) {
        update(id);
        changed(id);
      }
    },
    get: language => current.get(language)?.comments,
    rules: language => current.get(language)?.rules,
    languages: () => [...current.keys()],
    snapshot(key) {
      const values = [...current].filter(([, data]) => data[key]).map(([id, data]) => [id, data[key]]);
      return values.length ? Object.fromEntries(values) : undefined;
    },
    register(handle, languageId, configuration) {
      const data = syntax(configuration);
      if (!data || !token(languageId) || !languages.has(languageId)) return;
      registrations.set(handle, { languageId, syntax: data });
      update(languageId);
      changed(languageId);
    },
    unregister(handle) {
      const registration = registrations.get(handle);
      if (!registration) return;
      registrations.delete(handle);
      update(registration.languageId);
      changed(registration.languageId);
    },
  };
}
