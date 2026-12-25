// Settings of earlier versions of Code - OSS. It writes the new names and values
// into the files when it starts, from lists such as the one in migrateOptions.ts.
// Here they count as if they were written that way, also in files that only
// others may change. The window has the same rules, see settings/old.rs.
import { isDeepStrictEqual } from 'node:util';
import rules from './old-settings.json' with { type: 'json' };

const TYPES = 'editor.suggest.filteredTypes';
const object = value => !!value && typeof value === 'object' && !Array.isArray(value);
const matching = (list, value) => list.find(([old]) => isDeepStrictEqual(old, value));

/** What a setting has, and the settings without it. It can be inside of others, as in `"editor": {}`. */
function take(all, key) {
  if (Object.hasOwn(all, key)) {
    const { [key]: value, ...rest } = all;
    return { value, rest };
  }
  for (let at = key.indexOf('.'); at > 0; at = key.indexOf('.', at + 1)) {
    const outer = key.slice(0, at);
    const found = object(all[outer]) && take(all[outer], key.slice(at + 1));
    if (found) return { value: found.value, rest: { ...all, [outer]: found.rest } };
  }
}

function renewedBlock(all) {
  const add = (key, value) => { if (!take(all, key)) all = { ...all, [key]: value }; };
  for (const [key, list] of Object.entries(rules.values)) {
    const old = take(all, key), found = old && matching(list, old.value);
    if (!found) continue;
    all = old.rest;
    if (found[1] !== null) add(key, found[1]);
  }
  for (const [key, list] of Object.entries(rules.cases)) {
    const old = take(all, key), found = old && matching(list, old.value);
    if (!found) continue;
    all = old.rest;
    for (const [name, value] of Object.entries(found[1])) add(name, value);
  }
  for (const [key, name] of Object.entries(rules.names)) {
    const old = take(all, key);
    if (!old) continue;
    all = old.rest;
    add(name, old.value);
  }
  for (const [key, list] of Object.entries(rules.members)) {
    const old = take(all, key);
    if (!object(old?.value) || !Object.values(old.value).some(value => matching(list, value))) continue;
    all = old.rest;
    add(key, Object.fromEntries(Object.entries(old.value).map(([name, value]) => [name, matching(list, value)?.[1] ?? value])));
  }
  const types = take(all, TYPES);
  if (object(types?.value)) {
    all = types.rest;
    for (const [type, name] of Object.entries(rules.kinds)) if (types.value[type] === false) add(name, false);
  }
  for (const [name, [sound, announcement]] of Object.entries(rules.signals)) {
    const signal = {};
    for (const [part, key] of [['sound', sound], ['announcement', announcement]]) {
      const old = key && take(all, key);
      if (!old) continue;
      all = old.rest;
      signal[part] = typeof old.value === 'boolean' ? old.value ? 'auto' : 'off' : old.value;
    }
    if (Object.keys(signal).length) add(name, signal);
  }
  return all;
}

/** Settings with the names and values of today. A new name wins over its old one. */
export function renewed(settings) {
  const all = renewedBlock(settings);
  const blocks = Object.entries(all).filter(([key, value]) => key.startsWith('[') && object(value));
  return blocks.length ? { ...all, ...Object.fromEntries(blocks.map(([key, value]) => [key, renewedBlock(value)])) } : all;
}
