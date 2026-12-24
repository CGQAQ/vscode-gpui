// Which settings there are, and which files may have them. The build writes
// down those of VS Code itself, see build-schemas.mjs.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { OVERRIDE_PROPERTY_REGEX } from 'vs/platform/configuration/common/configurationRegistry.js';
import applicationKeys from './application-settings.json' with { type: 'json' };

const many = value => Array.isArray(value) ? value : value ? [value] : [];
const object = value => !!value && typeof value === 'object' && !Array.isArray(value);
const folderScopes = new Set(['resource', 'language-overridable', 'machine-overridable']);
const scopes = new Set(['application', 'machine', ...folderScopes]);
// Only the user's own settings may decide these.
export const isPersonal = scope => ['application', 'application-machine', 'machine'].includes(scope);
export const forFolder = scope => folderScopes.has(scope);

/** What a setting is as long as nobody says it. */
export function emptyValue(type) {
  switch (Array.isArray(type) ? type[0] : type) {
    case 'boolean': return false;
    case 'integer': case 'number': return 0;
    case 'string': return '';
    case 'array': return [];
    case 'object': return {};
    default: return null;
  }
}

/** Calls `use(key, schema, scope)` for each setting of extensions. The first one that has a name keeps it. */
export function declaredSettings(manifests, taken, use) {
  const seen = new Set();
  for (const { name, contributes } of manifests) {
    for (const group of many(contributes?.configuration)) {
      if (!object(group?.properties)) continue;
      for (const [key, schema] of Object.entries(group.properties)) {
        if (!object(schema) || !key.trim() || key === '__proto__' || OVERRIDE_PROPERTY_REGEX.test(key)) continue;
        if (seen.has(key) || taken.has(key)) {
          console.warn(`${name} can't add the setting ${key}. It is already there.`);
          continue;
        }
        seen.add(key);
        const scope = schema.scope ?? group.scope;
        use(key, schema, scopes.has(scope) ? scope : 'window');
      }
    }
  }
}

const list = name => Object.entries(JSON.parse(readFileSync(join(import.meta.dirname, 'schemas', name + '-settings.json'), 'utf8')));

/**
 * All settings that extensions can read and write, with their scopes. Those of
 * the app are in `defaults`, and `defaults` gets the ones of the extensions.
 */
export function settingRegistry(manifests, defaults) {
  const core = list('core'), git = list('git');
  const scopes = new Map(), usual = Object.create(null);
  for (const [key, item] of [...core, ...git]) {
    scopes.set(key, item.scope);
    if (item.default !== undefined) usual[key] = item.default;
  }
  for (const key of applicationKeys) if (!scopes.has(key)) scopes.set(key, 'application');
  for (const key of Object.keys(defaults)) if (!OVERRIDE_PROPERTY_REGEX.test(key) && !scopes.has(key)) scopes.set(key, 'window');
  // VS Code has more settings than the ones that are known here.
  const families = new Set(['codeGPUI', ...[...scopes.keys()].map(key => key.split('.')[0])]);
  declaredSettings(manifests, new Set(core.map(([key]) => key)), (key, schema, scope) => {
    scopes.set(key, scope);
    defaults[key] = schema.default === undefined ? emptyValue(schema.type) : schema.default;
  });
  return { usual, scopeOf: key => scopes.get(key), exists: key => scopes.has(key) || families.has(key.split('.')[0]) };
}

/** The settings that a file may have. Names that nobody knows stay. */
export function allowedSettings(raw, scopeOf, allows) {
  function part(path, value) {
    let known = path;
    while (known && !scopeOf(known)) known = known.slice(0, Math.max(known.lastIndexOf('.'), 0));
    if (known) return allows(scopeOf(known)) ? value : undefined;
    if (!object(value) || !Object.keys(value).length) return value;
    const inner = Object.entries(value).map(([key, item]) => [key, part(path + '.' + key, item)]).filter(([, item]) => item !== undefined);
    return inner.length ? Object.fromEntries(inner) : undefined;
  }
  const result = {};
  for (const [key, value] of Object.entries(raw)) {
    const left = OVERRIDE_PROPERTY_REGEX.test(key) && object(value) ? allowedSettings(value, scopeOf, allows) : part(key, value);
    if (left !== undefined) result[key] = left;
  }
  return result;
}
