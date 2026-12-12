import { createHash, randomUUID } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, realpathSync, renameSync, writeFileSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';
import { homedir } from 'node:os';
import { URI } from 'vs/base/common/uri.js';
import { ExtensionIdentifier, UNDEFINED_PUBLISHER } from 'vs/platform/extensions/common/extensions.js';
import { isEngineValid } from 'vs/platform/extensions/common/extensionValidator.js';
import { ConfigurationModelParser } from 'vs/platform/configuration/common/configurationModels.js';
import { NullLogService } from 'vs/platform/log/common/log.js';

const many = value => Array.isArray(value) ? value : value ? [value] : [];
const hash = value => createHash('sha256').update(value).digest('hex');
const read = path => JSON.parse(readFileSync(path, 'utf8').replace(/^\uFEFF/, ''));

// Only explicit roots enter this registry. Neither workspace files nor the
// user's VS Code installation can silently opt additional extensions in.
function loadExtension(root) {
  root = realpathSync(root);
  const manifest = read(join(root, 'package.json'));
  manifest.publisher ??= UNDEFINED_PUBLISHER;
  const { publisher, name, version, engines, contributes = {} } = manifest;
  if (![publisher, name].every(part => typeof part === 'string' && /^[\w-]+$/.test(part)) || !version) {
    throw new Error(`Invalid extension manifest in ${root}`);
  }
  const id = publisher + '.' + name;
  if (!engines?.vscode || !isEngineValid(engines.vscode, CODE_OSS_VERSION)) {
    throw new Error(`${id} requires VS Code ${engines?.vscode} (host ${CODE_OSS_VERSION})`);
  }
  if (!manifest.main && manifest.browser) throw new Error(`${id} requires a web worker host`);
  const nlsPath = join(root, 'package.nls.json');
  const nls = existsSync(nlsPath) ? read(nlsPath) : {};
  const label = value => {
    const text = typeof value === 'string' ? value : value?.value;
    const key = text?.match(/^%(.+)%$/)?.[1];
    return key ? nls[key]?.message ?? nls[key] ?? text : text;
  };
  const commands = many(contributes.commands).map(({ command, title, category }) => ({
    id: command, title: [label(category), label(title) || command].filter(Boolean).join(': '),
  }));
  const events = new Set(manifest.activationEvents);
  for (const command of commands) events.add('onCommand:' + command.id);
  for (const provider of many(contributes.authentication)) events.add('onAuthenticationRequest:' + provider.id);
  for (const language of many(contributes.languages)) events.add('onLanguage:' + language.id);
  const views = new Map();
  for (const view of Object.values(contributes.views ?? {}).flat()) {
    if (!view.id) continue;
    const command = view.id + '.focus';
    const title = label(view.name) || view.id;
    events.add('onView:' + view.id);
    views.set(command, { viewId: view.id, title, tree: view.type !== 'webview' });
    if (!commands.some(entry => entry.id === command)) commands.push({ id: command, title: 'Show ' + title });
  }
  const description = {
    ...manifest,
    identifier: new ExtensionIdentifier(id),
    extensionLocation: URI.file(root),
    isBuiltin: false, isUserBuiltin: false, isUnderDevelopment: false, targetPlatform: 'undefined',
  };
  return { description, views, events: [...events], info: { id, name: label(manifest.displayName) || name, version, commands } };
}

function model(value) {
  const parser = new ConfigurationModelParser('settings', new NullLogService());
  if (typeof value === 'string') parser.parse(value);
  else parser.parseRaw(value);
  return parser.configurationModel;
}

export function setup(workspace, roots, report) {
  const extensions = [];
  const activationEvents = Object.create(null);
  for (const root of roots) {
    try {
      const item = loadExtension(root);
      const key = item.info.id.toLowerCase();
      if (activationEvents[key]) throw new Error('Duplicate extension ' + key);
      activationEvents[key] = item.events;
      extensions.push(item);
    } catch (error) {
      report(error);
    }
  }
  const defaults = Object.create(null);
  defaults['editor.tabSize'] = 4;
  defaults['editor.insertSpaces'] = true;
  const languages = new Set(['plaintext', 'javascript', 'typescript', 'python', 'rust', 'json', 'markdown']);
  for (const { description: { contributes } } of extensions) {
    for (const lang of many(contributes?.languages)) languages.add(lang.id);
    for (const group of many(contributes?.configuration)) {
      for (const [key, schema] of Object.entries(group.properties ?? {})) {
        if (schema.default !== undefined) defaults[key] = schema.default;
      }
    }
  }

  const dataDir = resolve(process.env.CODE_GPUI_DATA_DIR || join(homedir(), '.code-gpui'));
  const id = hash(workspace);
  const storage = join(dataDir, 'state', id);
  const global = join(dataDir, 'state', 'global');
  for (const path of [storage, global]) mkdirSync(path, { recursive: true, mode: 0o700 });
  const stateFile = (shared, extension) => join(shared ? global : storage, hash(extension) + '.json');
  const settings = join(workspace, '.vscode', 'settings.json');
  const empty = model({});
  const allExtensions = extensions.map(entry => entry.description);

  return {
    info: extensions.map(entry => entry.info),
    views: new Map(extensions.flatMap(entry => [...entry.views])),
    languages,
    configuration: {
      defaults: model(defaults), policy: empty, application: empty, userLocal: empty, userRemote: empty,
      workspace: existsSync(settings) ? model(readFileSync(settings, 'utf8')) : empty,
      folders: [], configurationScopes: [],
    },
    storage: {
      $initializeExtensionStorage(shared, extension) {
        const path = stateFile(shared, extension);
        return existsSync(path) ? readFileSync(path, 'utf8') : undefined;
      },
      $setValue(shared, extension, value) {
        const path = stateFile(shared, extension);
        const temp = path + '.' + randomUUID();
        writeFileSync(temp, JSON.stringify(value), { mode: 0o600, flag: 'wx' });
        renameSync(temp, path);
      },
    },
    init: {
      version: CODE_OSS_VERSION, quality: 'stable', parentPid: process.ppid,
      environment: {
        appName: 'Code GPUI', appHost: 'desktop', appLanguage: 'en', appUriScheme: 'code-gpui',
        appRoot: URI.file(import.meta.dirname), isExtensionDevelopmentDebug: false,
        isExtensionTelemetryLoggingOnly: true,
        globalStorageHome: URI.file(join(dataDir, 'globalStorage')),
        workspaceStorageHome: URI.file(join(dataDir, 'workspaceStorage')),
      },
      workspace: { id, name: basename(workspace), configuration: null },
      extensions: {
        versionId: 1, allExtensions, activationEvents,
        myExtensions: allExtensions.map(ext => ext.identifier),
      },
      telemetryInfo: { sessionId: randomUUID(), machineId: '', sqmId: '', devDeviceId: '', firstSessionDate: '' },
      logLevel: 3, loggers: [], logsLocation: URI.file(join(dataDir, 'logs', id)),
      autoStart: true, remote: { isRemote: false, connectionData: null },
      consoleForward: { includeStack: false, logNative: false }, uiKind: 1,
    },
  };
}
