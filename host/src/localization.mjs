import { join } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { readContribution } from './contribution-file.mjs';
import { isLocalResource } from './webview-uri.mjs';

function languageTag(value) {
  if (typeof value !== 'string' || value.length > 64 ||
      !/^[a-z]{2,3}(?:[-_][a-z\d]{1,8})*$/i.test(value)) return;
  try { return new Intl.Locale(value.replaceAll('_', '-')).baseName.toLowerCase(); }
  catch { return; }
}

export function hostLanguage() {
  const raw = process.env.CODE_GPUI_LOCALE || process.env.LANG || Intl.DateTimeFormat().resolvedOptions().locale;
  const tag = languageTag(raw.replace(/(?:\.[\w-]+)?(?:@[\w-]+)?$/, ''));
  // Code OSS skips bundle lookup for its default language.
  return !tag || tag.startsWith('en-') ? 'en' : tag;
}

// Systems name the script of Chinese, and extensions the country.
const chinese = { 'zh-hans': 'zh-cn', 'zh-sg': 'zh-cn', 'zh-hant': 'zh-tw', 'zh-hk': 'zh-tw', 'zh-mo': 'zh-tw' };

function locales(language) {
  const result = [];
  for (let tag = languageTag(language); tag && tag !== 'en'; tag = tag.substring(0, tag.lastIndexOf('-'))) {
    result.push(tag);
  }
  const other = result.map(tag => chinese[tag]).find(Boolean);
  if (other && !result.includes(other)) result.push(other);
  return result;
}

// Validate before the pinned localization service joins manifest.l10n onto
// extensionLocation. Bad declarations must never escape or prevent activation.
function relativeParts(value) {
  if (typeof value !== 'string' || !value || value.length > 512 || !value.isWellFormed() ||
      /^[\\/]|[:?#\0]/.test(value)) return;
  const parts = value.split(/[\\/]/).filter(part => part && part !== '.');
  if (parts.length > 32 || parts.includes('..')) return;
  // Windows may drop trailing dots or spaces before resolving a name.
  if (process.platform === 'win32' && parts.some(part => /[. ]$/.test(part))) return;
  return parts;
}

export function bundleDirectory(value) {
  if (relativeParts(value)) return value.replaceAll('\\', '/');
}

const object = value => value && typeof value === 'object' && !Array.isArray(value);

async function read(root, parts, budget) {
  try {
    const text = await readContribution({ root, parts, path: join(root, ...parts) }, budget);
    const data = text && JSON.parse(text);
    if (object(data)) return data;
  } catch { /* Missing or malformed translations fall back to the default strings. */ }
}

// What language packs have for other extensions: the id, how well the language
// fits (0 is best), and the file.
function* translations(localizations, tags) {
  if (!Array.isArray(localizations)) return;
  for (const pack of localizations) {
    const rank = tags.indexOf(languageTag(pack?.languageId));
    if (rank < 0 || !Array.isArray(pack.translations)) continue;
    for (const item of pack.translations) {
      if (typeof item?.id !== 'string') continue;
      const parts = relativeParts(item.path);
      if (parts?.length && /\.json$/i.test(parts.at(-1))) yield { id: item.id.toLowerCase(), rank, parts };
    }
  }
}

/** The files with labels for other extensions, before any manifest is read for good. */
export async function packedMessages(roots, language, disabled = []) {
  const packs = new Map();
  const tags = locales(language);
  if (!tags.length) return packs;
  for (const root of roots) {
    if (!isLocalResource(URI.file(root))) continue;
    const manifest = await read(root, ['package.json'], { input: 4 * 1024 * 1024 });
    const localizations = manifest?.contributes?.localizations;
    if (!localizations || disabled.includes(`${manifest.publisher}.${manifest.name}`.toLowerCase())) continue;
    for (const { id, rank, parts } of translations(localizations, tags)) {
      if (!(packs.get(id)?.rank <= rank)) packs.set(id, { root, parts, rank });
    }
  }
  return packs;
}

// Manifest labels are needed during discovery, before any extension runs.
export async function packageMessages(root, language, pack) {
  const result = Object.create(null);
  if (!isLocalResource(URI.file(root))) return result;
  const budget = { input: 4 * 1024 * 1024 };
  function merge(messages) {
    for (const [key, value] of Object.entries(messages ?? {})) {
      const message = typeof value === 'string' ? value : value?.message;
      if (typeof message === 'string') result[key] = message;
    }
  }
  merge(await read(root, ['package.nls.json'], budget));
  // As in VS Code, the pack counts more than the files of the extension.
  const packed = pack && (await read(pack.root, pack.parts, budget))?.contents?.package;
  if (object(packed)) {
    merge(packed);
    return result;
  }
  for (const tag of locales(language)) {
    const messages = await read(root, ['package.nls.' + tag + '.json'], budget);
    if (messages) {
      merge(messages);
      break;
    }
  }
  return result;
}

const filename = tag => 'bundle.l10n.' + tag + '.json';
const key = uri => JSON.stringify([uri.authority ?? '', uri.path]);

export function createLocalization(extensions, language) {
  const tags = locales(language);
  const builtins = new Set(extensions.filter(e => e.isBuiltin).map(e => e.identifier.value.toLowerCase()));
  const packs = new Map();
  const allowed = new Map();
  const budget = { input: 32 * 1024 * 1024 };

  // Only enabled extension descriptions enter this registry. The URI in
  // $fetchBundleContents selects an entry and never supplies a filesystem path.
  for (const extension of extensions) {
    const location = extension.extensionLocation;
    if (!tags.length || !isLocalResource(location)) continue;
    const root = location.fsPath;
    const directory = relativeParts(extension.l10n);
    if (!extension.isBuiltin && directory) {
      const uri = URI.joinPath(location, ...directory, filename(language));
      allowed.set(key(uri), { root, files: tags.map(tag => [...directory, filename(tag)]) });
    }
    for (const { id, rank, parts } of translations(extension.contributes?.localizations, tags)) {
      if (builtins.has(id) && !(packs.get(id)?.rank < rank)) packs.set(id, { root, parts, rank });
    }
  }

  return {
    async $fetchBuiltInBundleUri(id, locale) {
      if (locale !== language || typeof id !== 'string') return;
      const pack = packs.get(id.toLowerCase());
      if (!pack) return;
      const uri = URI.file(join(pack.root, ...pack.parts));
      allowed.set(key(uri), { root: pack.root, files: [pack.parts], builtin: true });
      return uri;
    },
    async $fetchBundleContents(uri) {
      const entry = uri && isLocalResource(uri) && !uri.query && !uri.fragment &&
        typeof uri.path === 'string' && allowed.get(key(uri));
      if (entry) {
        for (const parts of entry.files) {
          const data = await read(entry.root, parts, budget);
          const messages = entry.builtin ? data?.contents?.bundle : data;
          if (object(messages) && Object.values(messages).every(value => typeof value === 'string')) {
            return JSON.stringify(data);
          }
        }
      }
      throw new Error('No valid local translation bundle');
    },
  };
}
