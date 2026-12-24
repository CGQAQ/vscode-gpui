import { OVERRIDE_PROPERTY_REGEX } from 'vs/platform/configuration/common/configurationRegistry.js';

// Nothing but a person's own settings may decide about these.
const own = /^(?:codeGPUI|extensions|http|security|telemetry|update)\./;
const everywhere = new Set(['application', 'machine']);
const many = value => Array.isArray(value) ? value : value ? [value] : [];
const object = value => !!value && typeof value === 'object' && !Array.isArray(value);
const merged = (old, value) => object(old) && object(value) ? { ...old, ...value } : value;

/** What the Git extension of VS Code says about commit messages. */
export const messageDefaults = { name: 'git', contributes: { configurationDefaults: {
  '[git-commit]': { 'editor.rulers': [50, 72], 'editor.wordWrap': 'off' },
} } };

/**
 * Extensions can give settings other defaults, in general or for languages:
 * `{ "[json]": { "editor.quickSuggestions": { "strings": true } } }`.
 * A later extension wins, and objects are put together.
 */
export function changedDefaults(manifests, defaults) {
  const fixed = new Set();
  for (const { contributes } of manifests) {
    for (const group of many(contributes?.configuration)) {
      for (const [key, schema] of Object.entries(group?.properties ?? {})) {
        if (everywhere.has(schema?.scope ?? group.scope)) fixed.add(key);
      }
    }
  }
  const changed = Object.create(null);
  const allowed = key => key !== '__proto__' && !own.test(key) && !fixed.has(key);
  for (const { name, contributes } of manifests) {
    const list = contributes?.configurationDefaults;
    if (!object(list)) continue;
    for (const [key, value] of Object.entries(list)) {
      if (OVERRIDE_PROPERTY_REGEX.test(key)) {
        if (!object(value)) continue;
        const block = changed[key] ??= Object.create(null);
        for (const [inner, v] of Object.entries(value)) if (allowed(inner)) block[inner] = merged(block[inner], v);
      } else if (allowed(key)) changed[key] = merged(Object.hasOwn(changed, key) ? changed[key] : defaults[key], value);
      else console.warn(`${name} can't change the default of ${key}.`);
    }
  }
  return changed;
}
