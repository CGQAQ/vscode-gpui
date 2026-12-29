// Schemas for settings, shortcuts, tasks and launch files. The build takes
// VS Code's own ones (see build-schemas.mjs). Here they are cut down to what
// this editor has, and completed with what the extensions bring.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { changeTexts, translator } from './schema-texts.mjs';
import { isForeign, textsOf } from './words.mjs';

const load = name => JSON.parse(readFileSync(join(import.meta.dirname, 'schemas', name + '.json'), 'utf8'));
let translate;
/** A schema of VS Code, in the language of the pack. */
function read(name) {
  if (!isForeign) return load(name);
  translate ??= translator(load('texts'), textsOf);
  return changeTexts(load(name), translate);
}
const many = value => Array.isArray(value) ? value : value ? [value] : [];
const object = value => !!value && typeof value === 'object' && !Array.isArray(value);
// VS Code counts them.
const scopes = [, 'application', 'machine', 'application', 'window', 'resource', 'language-overridable', 'machine-overridable'];
const file = { allowComments: true, allowTrailingCommas: true };

/** A part of a manifest with its texts instead of their names. */
function localized(value, label) {
  if (typeof value === 'string') return label(value).replace(/`#([\w.-]+)#`/g, '`$1`');
  if (Array.isArray(value)) return value.map(item => localized(item, label));
  if (!object(value)) return value;
  // Texts of extensions can also have a comment for translators.
  if (typeof value.value === 'string' && 'comment' in value) return localized(value.value, label);
  return Object.fromEntries(Object.entries(value).filter(([key]) => key !== '__proto__').map(([key, item]) => [key, localized(item, label)]));
}

/** Values to choose from where others are possible, too. */
const offer = values => values.length ? { examples: values } : {};

// VS Code fills in what is installed, and warns about all other values.
function open(schema) {
  if (!schema.enum?.every(value => value === null)) return schema;
  const { enum: none, errorMessage, ...rest } = schema;
  return rest;
}

/** The editor knows best what its settings do and which values it can use. */
function own({ help, default: value, choices, scope }, declared) {
  const empty = value === null || (object(value) && !Object.keys(value).length);
  const usual = empty && declared ? declared.default : value;
  const text = { markdownDescription: help, default: usual, scope };
  if (!declared) {
    const type = Array.isArray(usual) ? 'array' : usual === null ? undefined : typeof usual;
    const other = [...new Set(choices.map(value => typeof value))];
    return { ...type && { type: [...new Set([type, ...other])] }, ...text,
      ...offer(choices) };
  }
  const { description, enum: values, enumDescriptions, markdownEnumDescriptions, ...rest } = declared;
  if (!values) return { ...rest, ...text, ...offer(choices) };
  const texts = enumDescriptions ?? markdownEnumDescriptions;
  const usable = choices.filter(value => values.includes(value));
  const known = usable.length ? usable : values;
  return { ...rest, ...text, enum: known,
    ...texts && { markdownEnumDescriptions: known.map(value => texts[values.indexOf(value)] ?? '') } };
}

// VS Code writes these down while it runs.
function running(declared) {
  declared['workbench.editor.autoLockGroups'] = { type: 'object', scope: 4, additionalProperties: { type: 'boolean' },
    description: 'Kinds of editors that lock their group if they are the first in it.' };
  declared['workbench.externalUriOpeners'].additionalProperties.anyOf.at(-1).enum = ['workbench.integratedBrowser'];
  return declared;
}

function settingSchemas({ native, themes, defaults, extensions, languages }) {
  const declared = Object.fromEntries(Object.entries(running(read('all-settings'))).map(([key, schema]) => [key, open(schema)]));
  const ids = kind => extensions.flatMap(({ description }) => many(description.contributes?.[kind]).map(item => item?.id)).filter(Boolean);
  const names = { colorTheme: themes, iconTheme: ids('iconThemes'), productIconTheme: ['Default', ...ids('productIconThemes')] };
  const all = new Map();
  for (const key of Object.keys(defaults)) {
    if (declared[key]) all.set(key, { ...declared[key], scope: scopes[declared[key].scope], default: defaults[key] });
  }
  for (const item of native) {
    const choices = names[/^workbench\.(\w+Theme)$/.exec(item.key)?.[1]] ?? item.choices;
    all.set(item.key, own({ ...item, choices }, declared[item.key]));
  }
  for (const { description: { contributes }, label } of extensions) {
    for (const group of many(contributes?.configuration)) {
      for (const [key, schema] of Object.entries(group?.properties ?? {})) {
        if (object(schema)) all.set(key, { ...localized(schema, label), default: defaults[key], scope: schema.scope ?? group.scope ?? 'window' });
      }
    }
  }
  const choose = wanted => Object.fromEntries([...all].map(([key, { scope, ...schema }]) => [key, wanted(scope, key) ? schema
    : { doNotSuggest: true, deprecationMessage: 'This setting only has an effect in your user settings.' }]));
  const language = { type: 'object', description: 'Settings for one language.',
    properties: Object.fromEntries([...all].filter(([, { scope }]) => scope === 'language-overridable').map(([key, { scope, ...schema }]) => [key, schema])) };
  const blocks = Object.fromEntries([...languages].sort().map(id => [`[${id}]`, { $ref: '#/definitions/language', default: {} }]));
  const make = wanted => ({
    ...file, type: 'object', definitions: { language },
    properties: { ...choose(wanted), ...blocks }, patternProperties: { '^(\\[[^\\]]+\\])+$': { $ref: '#/definitions/language' } },
  });
  // Another computer can have a proxy of its own.
  const isElsewhere = (scope, key) => scope !== 'application' || /^http\.(?!proxyKerberosAllowedProxies)/.test(key);
  const user = make(() => true), local = make(scope => !['application', 'machine'].includes(scope));
  return { 'settings/user': user, 'settings/profile': user, 'settings/machine': make(isElsewhere), 'settings/workspace': local, 'settings/folder': local };
}

/** Later parts of a debugger add to the first one. */
function merge(target, source) {
  for (const [key, value] of Object.entries(source)) {
    if (object(target[key]) && object(value)) merge(target[key], value);
    else target[key] ??= value;
  }
}

function launchSchema(extensions) {
  const schema = read('launch');
  const debuggers = new Map(), wildcards = [];
  for (const { description: { contributes }, label } of extensions) {
    for (const item of many(contributes?.debuggers)) {
      if (typeof item?.type !== 'string') continue;
      const entry = localized(item, label);
      if (item.type === '*') wildcards.push(entry);
      else if (debuggers.has(item.type)) merge(debuggers.get(item.type), entry);
      else debuggers.set(item.type, entry);
    }
  }
  const task = { type: ['string', 'object'], defaultSnippets: [{ body: '$1' }] };
  const common = {
    name: { type: 'string', description: 'The name of the configuration in the list.', default: 'Launch' },
    preLaunchTask: { ...task, description: 'The task that runs before the program starts.' },
    postDebugTask: { ...task, description: 'The task that runs after the program ends.' },
    preRestartTask: { ...task, description: 'The task that runs first when you start the program again.' },
    postRestartTask: { ...task, description: 'The task that runs after preLaunchTask when you start the program again.' },
    debugServer: { type: 'number', default: 4711,
      description: 'For the development of debuggers: the port where the debug adapter waits on this computer.' },
    presentation: schema.properties.compounds.items.properties.presentation,
    internalConsoleOptions: { enum: ['neverOpen', 'openOnSessionStart', 'openOnFirstSessionStart'], default: 'openOnFirstSessionStart',
      description: 'When the Debug Console opens.' },
    suppressMultipleSessionWarning: { type: 'boolean', default: true,
      description: 'Start the same configuration more than once without a question.' },
  };
  const definitions = { common: { properties: common } };
  const items = { type: 'object', oneOf: [], defaultSnippets: [] };
  for (const [type, item] of debuggers) {
    for (const extra of wildcards) merge(item, structuredClone({ ...extra, type }));
    for (const [request, attributes] of Object.entries(item.configurationAttributes ?? {})) {
      if (!object(attributes)) continue;
      const properties = Object.fromEntries(Object.entries(attributes.properties ?? {}).filter(([, value]) => object(value)));
      Object.assign(properties, {
        type: { enum: [type], enumDescriptions: [item.label ?? type], description: 'The kind of debugger.',
          errorMessage: 'No installed extension has this debugger.' },
        request: { enum: [request], description: 'Whether to start a program or to attach to one.' },
      });
      for (const name of Object.keys(common)) properties[name] = { $ref: '#/definitions/common/properties/' + name };
      const platform = `${type}:${request}:platform`;
      const { type: _type, request: _request, name: _name, ...rest } = properties;
      definitions[platform] = { type: 'object', additionalProperties: false, properties: rest };
      const system = name => ({ $ref: '#/definitions/' + platform, description: `Other values for ${name}.` });
      items.oneOf.push({ ...attributes, type: 'object', additionalProperties: false,
        required: ['name', 'type', 'request', ...many(attributes.required)],
        properties: { ...properties, windows: system('Windows'), osx: system('macOS'), linux: system('Linux') } });
    }
    items.defaultSnippets.push(...many(item.configurationSnippets));
  }
  // Without a debugger, nothing can be said about a configuration.
  if (!items.oneOf.length) delete items.oneOf;
  schema.definitions = definitions;
  schema.properties.configurations.items = items;
  schema.properties.compounds.items.properties.configurations.items = { oneOf: [
    { type: 'string', description: 'The name of a configuration.' },
    { type: 'object', required: ['name'], properties: { name: { type: 'string', description: 'The name of a configuration.' },
      folder: { type: 'string', description: 'The name of its folder.' } } },
  ] };
  return schema;
}

function taskSchema(extensions) {
  const schema = read('tasks');
  const { taskRunnerConfiguration2, problemMatcherType2 } = schema.definitions;
  const kinds = taskRunnerConfiguration2.properties.tasks.items.oneOf;
  // The first one fits every kind of task, apart from an old property.
  const { customize, ...properties } = kinds[0].properties;
  const matchers = [];
  for (const { description: { contributes }, label } of extensions) {
    for (const item of many(contributes?.problemMatchers)) if (item?.name) matchers.push('$' + item.name);
    for (const item of many(contributes?.taskDefinitions)) {
      if (typeof item?.type !== 'string') continue;
      kinds.push({ ...kinds[0], required: [...many(item.required), 'type'], properties: { ...properties,
        type: { type: 'string', description: 'The kind of task.', enum: [item.type] }, ...localized(item.properties ?? {}, label) } });
    }
  }
  const [single, , list] = problemMatcherType2.oneOf;
  const names = [...new Set([...single.enum, ...matchers])];
  single.enum = names;
  list.items.anyOf[0].enum = names;
  return schema;
}

const workspaceSchema = {
  ...file, type: 'object', required: ['folders'],
  default: { folders: [{ path: '' }], settings: {} },
  properties: {
    folders: { type: 'array', description: 'The folders of the workspace.', items: { type: 'object', defaultSnippets: [{ body: { path: '$1' } }],
      properties: { path: { type: 'string', description: 'The path of the folder. It can start at the workspace file, like ../other.' },
        uri: { type: 'string', description: 'The URI of the folder.' }, name: { type: 'string', description: 'Another name for the folder.' } } } },
    settings: { default: {}, description: 'Settings for all folders.', $ref: 'vscode://schemas/settings/workspace' },
    launch: { default: { configurations: [], compounds: [] }, description: 'Launch configurations.', $ref: 'vscode://schemas/launch' },
    tasks: { default: { version: '2.0.0', tasks: [] }, description: 'Tasks.', $ref: 'vscode://schemas/tasks' },
    extensions: { default: {}, description: 'Recommended extensions.', $ref: 'vscode://schemas/extensions' },
  },
};

function shortcutSchema(titles, ids) {
  const known = [...new Set([...Object.keys(titles), ...ids.filter(id => !id.startsWith('_') && !id.startsWith('vscode.'))])];
  const names = prefix => ({ type: 'string', enum: known.map(id => prefix + id), enumDescriptions: known.map(id => titles[id] ?? '') });
  const command = { anyOf: [{ $ref: '#/definitions/commandNames' }, { type: 'string' }] };
  const several = { type: 'object', required: ['commands'], properties: { commands: { type: 'array', description: 'The commands to run, one after the other.',
    items: { anyOf: [...command.anyOf, { type: 'object', required: ['command'], properties: { command, args: { description: 'What the command gets.' } } }] } } } };
  const args = Object.entries({ ...read('arguments'), runCommands: several }).filter(([id]) => known.includes(id));
  const one = { anyOf: [...command.anyOf, names('-')] };
  return {
    ...file, type: 'array', title: 'Shortcuts', definitions: { commandNames: names('') },
    items: {
      type: 'object', required: ['key'],
      defaultSnippets: [{ label: 'New shortcut', body: { key: '$1', command: '$2', when: '$3' } }],
      properties: {
        key: { type: 'string', description: 'A key, or several keys with spaces between them.' },
        command: { description: 'The command that the key runs. A name after "-" takes the key away from that command.',
          anyOf: [{ if: { type: 'array' }, else: one, then: { not: { type: 'array' },
            errorMessage: 'Incorrect type. Expected "string". The field \'command\' does not support running multiple commands. Use command \'runCommands\' to pass it multiple commands to run.' } }, one] },
        when: { type: 'string', description: 'The key only works while this is true.' },
        args: { description: 'What the command gets.' },
      },
      allOf: args.map(([id, schema]) => ({
        if: { required: ['command'], properties: { command: { const: id } } }, then: { properties: { args: schema } },
      })),
    },
  };
}

/**
 * `extensions` are the loaded ones with a function for their texts, and
 * `parts` asks the editor for the settings, commands and conditions it has.
 * `commandIds` and `menuKeys` are the ones that the host knows.
 */
export function createSchemas({ extensions, defaults, languages, home, parts, commandIds, menuKeys }) {
  const infos = () => read('context-keys');
  async function made() {
    const { settings, themes, commands } = await parts([]);
    return {
      ...settingSchemas({ native: settings, themes, defaults, extensions, languages }),
      launch: launchSchema(extensions), tasks: taskSchema(extensions), workspaceConfig: workspaceSchema, keybindings: shortcutSchema(commands, commandIds()),
    };
  }
  return {
    async all() {
      return { home, schemas: Object.fromEntries(Object.entries(await made()).map(([name, schema]) => [name, JSON.stringify(schema)])) };
    },
    /** The text behind `vscode://schemas/name`, for people who want to read it. */
    async text(name) {
      let schema = (await made())[name];
      if (!schema && /^[a-z-]+$/.test(name)) try { schema = read(name); } catch { /* There is none. */ }
      return schema && JSON.stringify(schema, null, 2) + '\n';
    },
    /** Names for conditions, in shortcuts and in manifests. */
    async contextKeys() {
      const described = new Map(infos().map(info => [info.key, info]));
      const known = new Set(menuKeys());
      for (const key of (await parts([...described.keys()])).keys) known.add(key);
      return [...known].sort().map(key => described.get(key) ?? { key });
    },
  };
}
