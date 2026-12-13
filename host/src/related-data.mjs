// The proposed APIs currently return only command IDs and setting keys.
// Strip unknown properties before serialization, including provider metadata.
export const COMMAND = 2, SETTING = 4;
export const EMBEDDED = 1, RANKED = 2, CANCELED = 3;

export function queryText(value) {
  if (typeof value !== 'string' || !value.trim() || value.length > 1024 || !value.isWellFormed()) {
    throw new Error('Enter a non-empty search of at most 1024 characters.');
  }
  return value;
}

export function requestedTypes(types) {
  if (!Array.isArray(types) || types.length > 16) throw new Error('Invalid related information types.');
  return [...new Set(types.filter(type => type === COMMAND || type === SETTING))];
}

function validId(id) {
  return typeof id === 'string' && id.length <= 256 && /^[\w$-]+(?:[.:][\w$-]+)*$/.test(id);
}

export function relatedResults(items) {
  const results = [];
  if (!Array.isArray(items)) return results;
  for (const item of items.slice(0, 100)) {
    if (!item) continue;
    const { type, weight } = item;
    if (!Number.isFinite(weight)) continue;
    const key = type === COMMAND ? 'command' : type === SETTING ? 'setting' : undefined;
    const id = key && item[key];
    if (validId(id)) results.push({ type, weight, [key]: id });
  }
  return results;
}

export function settingsResult(value, query, limit) {
  if (value?.query !== query) return;
  const { kind, settings } = value;
  if (kind === CANCELED) return { kind, query, settings: [] };
  if (![EMBEDDED, RANKED].includes(kind) || !Array.isArray(settings)) return;
  const keys = new Set(settings.slice(0, 100).filter(validId));
  return { kind, query, settings: [...keys].slice(0, limit) };
}
