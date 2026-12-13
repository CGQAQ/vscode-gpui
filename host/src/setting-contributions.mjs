// The Settings UI receives presentation metadata only, never application
// settings values or executable Markdown. Discard unsupported constraints
// from the wire but keep these properties available via Open JSON.
const groups = value => Array.isArray(value) ? value : value ? [value] : [];
const scopes = new Set(['application', 'machine', 'window', 'resource', 'machine-overridable', 'language-overridable']);
const types = new Set(['string', 'integer', 'number', 'boolean']);
const plain = value => typeof value === 'string' ? value : '';
const sensitive = /password|credential|secret|token|api[._-]?key|private[._-]?key|authorization|connection[._-]?string/i;
const excluded = /^(?:chat|copilot|github\.copilot|telemetry|http|security|workbench\.trust)(?:\.|$)/i;

export function collectSettings(extensions, defaults) {
  const keys = new Map();
  let budget = 2 * 1024 * 1024;
  for (const { description, info, label } of extensions) {
    for (const group of groups(description.contributes?.configuration)) {
      if (!group?.properties || typeof group.properties !== 'object') continue;
      for (const [key, schema] of Object.entries(group.properties)) {
        if (!schema || typeof schema !== 'object' || schema.included === false || schema.secret
            || schema.format === 'password' || sensitive.test(key) || excluded.test(key)
            || key.length > 256 || !/^[\w-]+(?:\.[\w-]+)*$/.test(key)
            || key.split('.').some(k => ['__proto__', 'constructor', 'prototype'].includes(k))) continue;
        const scope = schema.scope ?? group.scope ?? 'window';
        if (!scopes.has(scope)) continue;
        const localized = value => plain(label(typeof value === 'string' ? value : plain(value?.value))).slice(0, 1024);
        const help = localized(schema.markdownDescription || schema.description);
        const title = localized(group.title) || plain(info.name).slice(0, 128) || info.id;
        const type = schema.type;
        const scalar = value => typeof value === type || (type === 'integer' && Number.isSafeInteger(value));
        const enumerated = Array.isArray(schema.enum) && schema.enum.length > 0
          && schema.enum.length <= 64 && schema.enum.every(scalar);
        const simple = types.has(type) && (!schema.enum || enumerated)
          && !['pattern', 'format', 'anyOf', 'oneOf', 'allOf', 'not', 'multipleOf',
            'exclusiveMinimum', 'exclusiveMaximum', 'const', '$ref', 'editPresentation']
            .some(k => Object.hasOwn(schema, k));
        const kind = simple ? type : 'json';
        const choices = enumerated && simple ? schema.enum : kind === 'boolean' && simple ? [true, false] : [];
        const property = {
          key, owner: info.id, title, help, scope, kind, choices,
          labels: choices.map((_, i) => localized(schema.enumItemLabels?.[i])),
          descriptions: choices.map((_, i) => localized((schema.markdownEnumDescriptions ?? schema.enumDescriptions)?.[i])),
        };
        if (simple && scalar(defaults[key])) property.default = defaults[key];
        for (const name of ['minimum', 'maximum', 'minLength', 'maxLength']) {
          if (Number.isFinite(schema[name])) property[name] = schema[name];
        }
        const size = Buffer.byteLength(JSON.stringify(property));
        if (size > 32768) continue;
        if (size > budget || keys.size >= 2048) return [...keys.values()];
        budget -= size;
        keys.set(key, property);
      }
    }
  }
  return [...keys.values()];
}
