// Only bounded presentation metadata and schema defaults go to the Settings
// editor. Current values come from the native reader for the selected scope.
import { say } from './words.mjs';

const groups = value => Array.isArray(value) ? value : value ? [value] : [];
const scopes = new Set(['application', 'machine', 'window', 'resource', 'machine-overridable', 'language-overridable']);
const types = new Set(['string', 'integer', 'number', 'boolean']);
const words = list => Array.isArray(list) ? list.filter(word => typeof word === 'string' && word.length <= 64).slice(0, 16) : [];
const plain = value => typeof value === 'string' ? value : '';
const sensitive = /password|passwd|passcode|passphrase|credential|secret|token|apikey|privatekey|signingkey|bearer|authorization|connectionstring|accesskey|cookie|headers/i;
const excluded = /^(?:chat|copilot|github\.copilot|telemetry|http|security|workbench\.trust)(?:\.|$)/i;
const object = value => !!value && typeof value === 'object' && !Array.isArray(value);
const safe = name => typeof name === 'string' && !!name && name.length <= 256 && !/[\x00-\x1f\x7f]/.test(name)
  && !sensitive.test(name.replace(/[^a-z0-9]/gi, '')) && !/(?:^|[^a-z0-9])(?:auth|pwd|jwt)(?:$|[^a-z0-9])/i.test(name)
  && !name.split('.').some(k => ['__proto__', 'constructor', 'prototype'].includes(k));
const hidden = schema => !object(schema) || schema.included === false || schema.secret || schema.sensitive ||
  schema.writeOnly || schema.format === 'password';
const unsupported = schema => [
  'anyOf', 'oneOf', 'allOf', 'not', 'const', '$ref', 'if', 'then', 'else', 'patternProperties', 'propertyNames', 'dependencies',
  'dependentSchemas', 'dependentRequired', 'unevaluatedProperties', 'contains', 'prefixItems', 'additionalItems', 'readOnly',
].some(k => Object.hasOwn(schema, k));
// The window checks texts without JavaScript, which knows a little more.
const portable = pattern => {
  if (pattern.length > 1024 || /\(\?<?[=!]|\\(?:[1-9k]|c[a-z]|u(?!\{))/i.test(pattern)) return false;
  try { return !!new RegExp(pattern); } catch { return false; }
};
const formats = {
  'color-hex': ['^#(?:[0-9A-Fa-f]{3,4}|[0-9A-Fa-f]{6}|[0-9A-Fa-f]{8})$', say('Invalid color format. Use #RGB, #RGBA, #RRGGBB or #RRGGBBAA.')],
  uri: ['^[^:/?#]+:', say('URI with a scheme is expected.')], 'uri-reference': ['.', say('URI expected.')],
};
const numeric = ['minimum', 'maximum', 'exclusiveMinimum', 'exclusiveMaximum', 'multipleOf'];
const count = n => n === undefined || (Number.isSafeInteger(n) && n >= 0 && n <= 2147483647);
const valid = (field, value) => {
  if (field.kind === 'string') {
    if (typeof value !== 'string' || value.length < (field.minLength ?? 0) ||
        value.length > (field.maxLength ?? Infinity) || (!field.multiline && /[\r\n]/.test(value))) return false;
  } else if (field.kind === 'boolean') {
    if (typeof value !== 'boolean') return false;
  } else if (!Number.isFinite(value) || (field.kind === 'integer' && !Number.isSafeInteger(value)) ||
      value < (field.minimum ?? -Infinity) || value > (field.maximum ?? Infinity)) return false;
  return !field.choices.length || field.choices.includes(value);
};

function scalar(schema, localized) {
  if (hidden(schema) || unsupported(schema)) return;
  const kind = schema.type ?? (Array.isArray(schema.enum) ? typeof schema.enum[0] : undefined);
  if (!types.has(kind) || !count(schema.minLength) || !count(schema.maxLength) ||
      numeric.some(name => schema[name] !== undefined && !Number.isFinite(schema[name])) || schema.multipleOf <= 0 ||
      schema.minLength > schema.maxLength || schema.minimum > schema.maximum) return;
  const field = { kind, choices: [] };
  for (const name of ['minimum', 'maximum', 'minLength', 'maxLength']) {
    if (schema[name] !== undefined) field[name] = schema[name];
  }
  for (const [name, its] of [['exclusiveMinimum', 'above'], ['exclusiveMaximum', 'below'], ['multipleOf', 'multipleOf']]) {
    if (schema[name] !== undefined) field[its] = schema[name];
  }
  if (kind === 'string') {
    const [usual, reason] = formats[schema.format] ?? [];
    const pattern = schema.pattern ?? usual;
    if (pattern !== undefined) {
      if (typeof pattern !== 'string' || !portable(pattern)) return;
      Object.assign(field, { pattern, patternError: localized(schema.patternErrorMessage) || (schema.pattern ? '' : reason) });
    }
    if (schema.editPresentation === 'multilineText') field.multiline = true;
  }
  const choices = schema.enum !== undefined ? schema.enum : (kind === 'boolean' ? [true, false] : []);
  if (!Array.isArray(choices) || choices.length > 64 || (schema.enum !== undefined && !choices.length) ||
      !choices.every(value => valid(field, value))) return;
  field.choices = choices;
  field.labels = choices.map((_, i) => localized(schema.enumItemLabels?.[i]));
  field.descriptions = choices.map((_, i) => localized((schema.markdownEnumDescriptions ?? schema.enumDescriptions)?.[i]));
  return field;
}

function collection(schema, value, localized) {
  const array = schema.type === 'array';
  if ((!array && schema.type !== 'object') || unsupported(schema) || schema.enum !== undefined) return;
  const minCount = (array ? schema.minItems : schema.minProperties) ?? 0;
  const maxCount = array ? schema.maxItems : schema.maxProperties;
  if (!count(minCount) || !count(maxCount) || minCount > maxCount || minCount > 128) return;
  const fields = [];
  const metadata = { fields, minCount, maxCount };
  if (array) {
    const entry = scalar(schema.items, localized);
    if (!entry || (schema.uniqueItems !== undefined && typeof schema.uniqueItems !== 'boolean')) return;
    if (value !== undefined && (!Array.isArray(value) || value.length > 128 || !value.every(v => valid(entry, v)))) return;
    metadata.entry = entry;
    metadata.unique = !!schema.uniqueItems;
  } else {
    if (schema.properties !== undefined && !object(schema.properties)) return;
    for (const [key, child] of Object.entries(schema.properties ?? {})) {
      const field = scalar(child, localized);
      if (fields.length >= 64 || !safe(key) || !field) return;
      fields.push({ ...field, key, help: localized(child.markdownDescription || child.description) });
    }
    const extra = schema.additionalProperties;
    if (extra !== undefined && typeof extra !== 'boolean') {
      metadata.entry = scalar(extra, localized);
      if (!metadata.entry) return;
    }
    if (!fields.length && !metadata.entry) return;
    const required = schema.required ?? [];
    if (!Array.isArray(required) || required.length > 64 ||
        !required.every(key => fields.some(field => field.key === key))) return;
    metadata.required = required;
    if (value !== undefined) {
      if (!object(value) || Object.keys(value).length > 128) return;
      for (const [key, v] of Object.entries(value)) {
        const field = fields.find(item => item.key === key) ?? metadata.entry;
        if (!safe(key) || !field || !valid(field, v)) return;
      }
    }
  }
  return { kind: schema.type, collection: metadata, default: value };
}

export function collectSettings(extensions, defaults) {
  const keys = new Map();
  let budget = 2 * 1024 * 1024;
  for (const { description, info, label } of extensions) {
    // Categories without an order keep their place after the others.
    const categories = groups(description.contributes?.configuration);
    const order = group => typeof group?.order === 'number' ? group.order : Infinity;
    const ranked = [...categories].sort((a, b) => order(a) === order(b) ? 0 : order(a) - order(b));
    const localized = value => plain(label(typeof value === 'string' ? value : plain(value?.value))).slice(0, 1024);
    const heading = group => localized(group?.title) || plain(info.name).slice(0, 128) || info.id;
    const headings = [...new Set(ranked.map(heading))];
    // These only count in a trusted folder. The page can look for them.
    const restricted = new Set([description.capabilities?.untrustedWorkspaces?.restrictedConfigurations].flat());
    for (const group of categories) {
      if (!group?.properties || typeof group.properties !== 'object') continue;
      for (const [key, schema] of Object.entries(group.properties)) {
        if (hidden(schema) || !safe(key) || excluded.test(key) || !/^[\w-]+(?:[./][\w-]+)*$/.test(key)) continue;
        const wanted = schema.scope ?? group.scope, scope = scopes.has(wanted) ? wanted : 'window';
        // The first extension with a name keeps it.
        if (keys.has(key)) continue;
        const deprecated = localized(schema.markdownDeprecationMessage || schema.deprecationMessage);
        // A row has one line, and shows names of settings without their marks.
        const help = [deprecated, localized(schema.markdownDescription || schema.description)].filter(Boolean).join(' ')
          .replace(/`#([^#`]+)#`/g, '$1');
        const title = heading(group);
        const base = { key, owner: info.id, title, help, scope, kind: 'json', choices: [],
          deprecated: deprecated ? true : undefined,
          rank: headings.indexOf(title),
          extension: headings.length > 1 ? plain(info.name).slice(0, 128) || info.id : title,
          order: Number.isFinite(schema.order) ? schema.order : undefined, tags: [...words(schema.tags), ...restricted.has(key) ? ['requireTrustedWorkspace'] : []], keywords: words(schema.keywords) };
        const simple = scalar(schema, localized);
        const shape = simple ?? collection(schema, defaults[key], localized);
        let property = { ...base, ...shape };
        if (simple && valid(simple, defaults[key])) property.default = defaults[key];
        let size = Buffer.byteLength(JSON.stringify(property));
        if (size > 32768 && property.collection) {
          property = base;
          size = Buffer.byteLength(JSON.stringify(property));
        }
        if (size > 32768) continue;
        if (size > budget || keys.size >= 2048) return [...keys.values()];
        budget -= size;
        keys.set(key, property);
      }
    }
  }
  return [...keys.values()];
}
