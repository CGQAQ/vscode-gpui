import { dirname, join } from 'node:path';
import { randomUUID } from 'node:crypto';
import { isDeepStrictEqual } from 'node:util';
import {
  existsSync, lstatSync, mkdirSync, readFileSync, renameSync, rmSync, unwatchFile, watchFile, writeFileSync,
} from 'node:fs';
import { URI } from 'vs/base/common/uri.js';
import { parse, parseTree, createScanner, SyntaxKind, findNodeAtLocation } from 'vs/base/common/json.js';
import { applyEdits, setProperty } from 'vs/base/common/jsonEdit.js';
import { overrideIdentifiersFromKey } from 'vs/platform/configuration/common/configurationRegistry.js';
import { ConfigurationModelParser } from 'vs/platform/configuration/common/configurationModels.js';
import { NullLogService } from 'vs/platform/log/common/log.js';
import { ConfigurationTarget } from 'vs/platform/configuration/common/configuration.js';
import { containingFolder, hasWorkspace } from './workspace.mjs';
import applicationKeys from './application-settings.json' with { type: 'json' };

const EVERYWHERE = 'workbench.settings.applyToAllProfiles';

function model(raw) {
  const parser = new ConfigurationModelParser('settings', new NullLogService());
  parser.parseRaw(raw);
  return parser.configurationModel;
}

function read(path) {
  const text = existsSync(path) ? readFileSync(path, 'utf8') : '';
  const errors = [];
  const raw = parse(text.replace(/^\uFEFF/, '').trim() || '{}', errors, { allowTrailingComma: true });
  if (errors.length || !raw || typeof raw !== 'object' || Array.isArray(raw)) {
    throw new Error('Invalid JSONC object in ' + path);
  }
  return { raw, text };
}

// Delete the property and one separator, leaving surrounding comments in
// place even for the last setting in an object.
function removal(text, path) {
  const node = findNodeAtLocation(parseTree(text), path)?.parent;
  if (!node) return [];
  const edits = [{ offset: node.offset, length: node.length, content: '' }];
  const scanner = createScanner(text, true);
  const removeComma = after => {
    scanner.setPosition(after.offset + after.length);
    if (scanner.scan() !== SyntaxKind.CommaToken) return false;
    edits.push({ offset: scanner.getTokenOffset(), length: 1, content: '' });
    return true;
  };
  const siblings = node.parent.children;
  const index = siblings.indexOf(node);
  if (!removeComma(node) && index > 0) removeComma(siblings[index - 1]);
  return edits.sort((a, b) => a.offset - b.offset);
}

// The user settings of a profile. The default profile decides about settings
// of the whole application, and about those that it applies to all profiles.
export function profileSettings(own, shared, everywhere) {
  const result = {};
  for (const [taken, wanted] of [[own, false], [shared, true]]) {
    for (const [key, value] of Object.entries(taken)) {
      if (!key.startsWith('[') || !value || typeof value !== 'object' || Array.isArray(value)) {
        if (everywhere.has(key) === wanted) result[key] = value;
        continue;
      }
      const group = Object.entries(value).filter(([name]) => everywhere.has(name) === wanted);
      if (group.length) result[key] = { ...result[key], ...Object.fromEntries(group) };
    }
  }
  return result;
}

// Settings for one document. A folder of a multi-root workspace adds its own
// layer, and the document's language can override any of them.
export function documentSettings({ defaults, userLocal, workspace, folders }, { path, languageId, notebook }) {
  // A cell is where its notebook is.
  const file = notebook?.uri.fsPath ?? path;
  const folder = file && containingFolder(folders.map(([uri, model]) => ({ uri, model })), file);
  return defaults.merge(userLocal, workspace, ...(folder ? [folder.model] : [])).override(languageId);
}

export function createSettings(workspace, dataDir, defaults, { resourceKeys, applicationScope = [], userFile }, report, mode = { trusted: true }) {
  const sharedFile = join(dataDir, 'settings.json');
  const ownFile = userFile || sharedFile;
  const always = new Set([...applicationKeys, EVERYWHERE, ...applicationScope]);
  let everywhere = always;
  const file = workspace.configuration?.fsPath;
  let folders;
  const folderSettings = folder => join(folder.uri.fsPath, '.vscode', 'settings.json');
  // A plain folder supplies workspace settings. A saved workspace supplies
  // its own settings plus one resource-specific layer per folder. In
  // Restricted Mode nobody reads or writes them.
  const paths = new Map();
  function bindPaths() {
    folders = file || workspace.folders.length > 1 ? workspace.folders : [];
    paths.clear();
    paths.set('userLocal', ownFile);
    if (ownFile !== sharedFile) paths.set('application', sharedFile);
    if (!mode.trusted) return;
    if (file) paths.set('workspace', file);
    else if (workspace.folders.length === 1) paths.set('workspace', folderSettings(workspace.folders[0]));
    for (const folder of folders) paths.set(folder.index, folderSettings(folder));
  }
  bindPaths();
  const empty = model({});
  const configuration = {
    defaults: model(defaults), policy: empty, application: empty, userRemote: empty,
    workspace: empty, userLocal: empty, folders: folders.map(folder => [folder.uri, empty]), configurationScopes: [],
  };
  const previous = {};
  let api, onChange;

  // While somebody looks for the reason of a problem, own settings can be off.
  const plain = process.env.CODE_GPUI_PLAIN_SETTINGS === '1';
  function load(scope, get = path => read(path).raw) {
    const path = paths.get(scope);
    let data = plain && ['userLocal', 'application'].includes(scope) ? {} : get(path);
    if (scope === 'userLocal' && paths.has('application')) {
      const shared = get(sharedFile);
      const chosen = Array.isArray(shared[EVERYWHERE]) ? shared[EVERYWHERE] : [];
      everywhere = new Set([...always, ...chosen]);
      if (!plain) data = profileSettings(data, shared, everywhere);
    }
    const raw = scope === 'workspace' && file ? data.settings ?? {} : data;
    if (typeof raw !== 'object' || Array.isArray(raw)) throw new Error('Invalid settings object in ' + path);
    previous[scope] = raw;
    if (typeof scope === 'number') configuration.folders[scope][1] = model(raw);
    else configuration[scope] = model(raw);
  }

  async function publish(changes, force = false) {
    const keys = new Set(), overrides = new Map();
    for (const [old = {}, raw = {}] of changes) {
      // Ordinary object equality ignores key order. The pinned model merges
      // overlapping language groups in declaration order, so reordering
      // existing groups can change the result without changing any value.
      const common = (a, b) => Object.keys(a).filter(key =>
        Object.hasOwn(b, key) && overrideIdentifiersFromKey(key).length > 1);
      const before = common(old, raw);
      const reordered = !isDeepStrictEqual(before, common(raw, old));
      for (const key of new Set([...Object.keys(old), ...Object.keys(raw)])) {
        const languages = overrideIdentifiersFromKey(key);
        if (!(reordered && languages.length > 1) && isDeepStrictEqual(raw[key], old[key])) continue;
        keys.add(key);
        for (const language of languages) {
          overrides.set(language, [...new Set([...(overrides.get(language) ?? []),
            ...Object.keys(raw[key] ?? {}), ...Object.keys(old[key] ?? {})])]);
        }
      }
    }
    if (api && (keys.size || force)) {
      onChange?.();
      await api.$acceptConfigurationChanged(configuration, { keys: [...keys], overrides: [...overrides] });
    }
  }

  async function refresh(scope) {
    if (scope === 'application') scope = 'userLocal';
    const old = previous[scope];
    load(scope);
    await publish([[old, previous[scope]]]);
  }

  function loadAll() {
    // A file with a mistake doesn't stop the others.
    const sound = path => {
      try { return read(path).raw; } catch (error) { report(error); return {}; }
    };
    for (const scope of paths.keys()) {
      if (scope === 'application') continue;
      try { load(scope, sound); } catch (error) { report(error); }
    }
  }
  loadAll();

  const listeners = new Map();
  function stop() {
    for (const [path, listener] of listeners) unwatchFile(path, listener);
    listeners.clear();
  }
  function watch() {
    for (const [scope, path] of paths) {
      const listener = () => {
        if (listeners.get(path) === listener) refresh(scope).catch(report);
      };
      listeners.set(path, listener);
      watchFile(path, { persistent: false, interval: 350 }, listener);
    }
  }
  function snapshot() {
    return new Map([...paths].map(([scope, path]) => [
      typeof scope === 'number' ? path : scope, previous[scope],
    ]));
  }
  async function rebind() {
    // Scope numbers shift on insertion or reorder. Compare layers by path
    // and publish one coherent snapshot, including removed settings.
    const before = snapshot();
    stop();
    for (const scope of paths.keys()) delete previous[scope];
    bindPaths();
    configuration.workspace = configuration.userLocal = empty;
    configuration.folders = folders.map(folder => [folder.uri, empty]);
    loadAll();
    watch();
    const after = snapshot();
    const scopes = new Set([...before.keys(), ...after.keys()]);
    await publish([...scopes].map(scope => [before.get(scope), after.get(scope)]), true);
  }

  async function update(target, key, value, overrides, scopeToLanguage) {
    const resource = URI.revive(overrides?.resource);
    const folder = resource?.scheme === 'file' ? containingFolder(folders, resource.fsPath) : undefined;
    // Only explicit Global updates may modify the user file. For an omitted
    // target mirror MainThreadConfiguration's workspace / resource distinction.
    if (target == null && resource && folders.length && resourceKeys.has(key)) {
      target = ConfigurationTarget.WORKSPACE_FOLDER;
    }
    // Without a workspace, only the user file is left.
    const shown = hasWorkspace(workspace);
    if (target == null && !shown) target = ConfigurationTarget.USER;
    let scope = 'workspace';
    // This allowlist is a separate user opt-in. A provider must not be
    // able to enroll itself via workspace.getConfiguration().update().
    if (target === ConfigurationTarget.USER && key === 'http.proxyKerberosAllowedProxies' && value !== undefined) {
      throw new Error('Set allowed Kerberos proxies directly in user settings.');
    }
    if (target === ConfigurationTarget.USER) {
      scope = paths.has('application') && everywhere.has(key) ? 'application' : 'userLocal';
    }
    else if (target === ConfigurationTarget.WORKSPACE_FOLDER && folders.length) {
      if (!folder) throw new Error('Folder settings require a resource in the workspace');
      scope = folder.index;
    }
    const path = paths.get(scope);
    if (!path && !mode.trusted && shown) throw new Error('The settings of a workspace can\'t change in Restricted Mode.');
    if (!path) throw new Error(shown ? 'Save the workspace to a file first.' : 'Open a folder to give it settings of its own.');
    if (scope === 'workspace' && file && !existsSync(file)) throw new Error('Missing workspace file');
    const { text, raw } = read(path);
    const values = scope === 'workspace' && file ? raw.settings : raw;
    const language = overrides?.overrideIdentifier;
    const section = '[' + language + ']';
    const override = language && (scopeToLanguage ?? Object.hasOwn(values?.[section] ?? {}, key));
    const property = override ? [section, key] : [key];
    if (scope === 'workspace' && file) property.unshift('settings');
    const bom = text.startsWith('\uFEFF') ? '\uFEFF' : '';
    const original = text.slice(bom.length) || '{}\n';
    const edits = value === undefined ? removal(original, property) : setProperty(original, property, value, { tabSize: 2, insertSpaces: true,
      eol: text.includes('\r\n') ? '\r\n' : '\n' });
    if (!edits.length) return;
    const updated = bom + applyEdits(original, edits);
    mkdirSync(dirname(path), { recursive: true });
    const stat = lstatSync(path, { throwIfNoEntry: false });
    if (stat && !stat.isFile()) throw new Error('Settings path must be a regular file');
    const temp = path + '.' + randomUUID();
    writeFileSync(temp, updated, { flag: 'wx', mode: stat?.mode ?? 0o600 });
    try {
      read(temp); // Never replace a settings file with invalid JSONC.
      if (read(path).text !== text) throw new Error('Settings changed during update');
      renameSync(temp, path);
    } finally {
      rmSync(temp, { force: true });
    }
    await refresh(scope);
  }
  return {
    configuration, rebind, stop,
    start(proxy, changed) {
      api = proxy;
      onChange = changed;
      watch();
    },
    service: {
      $updateConfigurationOption: update,
      $removeConfigurationOption: (target, key, overrides, language) => update(target, key, undefined, overrides, language),
    },
    userFile: paths.get('userLocal'),
    refreshUser: () => refresh('userLocal'),
  };
}
