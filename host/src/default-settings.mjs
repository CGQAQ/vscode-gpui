import { OVERRIDE_PROPERTY_REGEX } from 'vs/platform/configuration/common/configurationRegistry.js';
import { isPersonal } from './setting-scopes.mjs';

// Nothing but a person's own settings may decide about these.
const own = /^(?:codeGPUI|extensions|http|security|telemetry|update)\./;
const object = value => !!value && typeof value === 'object' && !Array.isArray(value);
const merged = (old, value) => object(old) && object(value) ? { ...old, ...value } : value;

/** What the Git extension of VS Code says about commit messages. */
export const messageDefaults = { name: 'git', title: 'Git', contributes: { configurationDefaults: {
  '[git-commit]': { 'editor.rulers': [50, 72], 'editor.wordWrap': 'off' },
} } };

/**
 * Extensions can give settings other defaults, in general or for languages:
 * `{ "[json]": { "editor.quickSuggestions": { "strings": true } } }`.
 * A later extension wins, and objects are put together. `sources` has the
 * titles of the extensions that decided, in the same places.
 */
export function changedDefaults(manifests, defaults, scopeOf) {
  const changed = Object.create(null), parts = Object.create(null);
  // Several extensions can each decide about a part of an object.
  const note = (block, key, value, title) => {
    const known = object(value) && !block[key]?.has(null) ? block[key] : undefined;
    block[key] = known ?? new Map();
    for (const part of object(value) ? Object.keys(value) : [null]) block[key].set(part, title);
  };
  const allowed = key => key !== '__proto__' && !own.test(key) && !isPersonal(scopeOf(key));
  for (const { name, title = name, contributes } of manifests) {
    const list = contributes?.configurationDefaults;
    if (!object(list)) continue;
    for (const [key, value] of Object.entries(list)) {
      if (OVERRIDE_PROPERTY_REGEX.test(key)) {
        if (!object(value)) continue;
        const block = changed[key] ??= Object.assign(Object.create(null), defaults[key]);
        for (const [inner, v] of Object.entries(value)) if (allowed(inner)) {
          block[inner] = merged(block[inner], v);
          note(parts[key] ??= Object.create(null), inner, v, title);
        }
      } else if (allowed(key)) {
        changed[key] = merged(Object.hasOwn(changed, key) ? changed[key] : defaults[key], value);
        note(parts, key, value, title);
      } else console.warn(`${name} can't change the default of ${key}.`);
    }
  }
  const titles = block => Object.fromEntries(Object.entries(block).map(([key, from]) =>
    [key, from instanceof Map ? [...new Set(from.values())] : titles(from)]));
  return { changed, sources: titles(parts) };
}
