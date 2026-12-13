// The host resolves language-configuration files once, independently of code
// activation. API registrations then override that language until disposed.
import { join } from 'node:path';
import { parse } from 'vs/base/common/json.js';
import { readContribution } from './contribution-file.mjs';

const token = value => typeof value === 'string' && value.trim() && value.isWellFormed()
  && !/[\r\n\0]/.test(value) && Buffer.byteLength(value) <= 128;

function syntax(data) {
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

async function load(root, parts, budget) {
  const text = await readContribution({ root, parts, path: join(root, ...parts) }, budget);
  if (!text) return;
  const errors = [];
  const data = parse(text, errors, { allowTrailingComma: true });
  if (!errors.length) return syntax(data?.comments);
}

async function contributions(extensions) {
  const files = new Map(), declarations = new Map();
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
      if (files.get(key)) declarations.set(id, files.get(key));
    }
  }
  return declarations;
}

export async function createComments(extensions, languages, send) {
  const defaults = await contributions(extensions);
  const current = new Map(defaults);
  const registrations = new Map();
  function publish(languageId, comments) {
    if (current.get(languageId) === comments) return;
    if (comments) current.set(languageId, comments);
    else current.delete(languageId);
    send({ type: 'languageComments', languageId, comments });
  }
  return {
    get: language => current.get(language),
    snapshot: () => current.size ? Object.fromEntries(current) : undefined,
    register(handle, languageId, configuration) {
      const comments = syntax(configuration?.comments);
      if (!comments || !token(languageId) || !languages.has(languageId)) return;
      registrations.set(handle, { languageId, comments });
      publish(languageId, comments);
    },
    unregister(handle) {
      const registration = registrations.get(handle);
      if (!registration) return;
      registrations.delete(handle);
      const { languageId, comments } = registration;
      if (current.get(languageId) !== comments) return;
      let next = defaults.get(languageId);
      for (const item of registrations.values()) if (item.languageId === languageId) next = item.comments;
      publish(languageId, next);
    },
  };
}
