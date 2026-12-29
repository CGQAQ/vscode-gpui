import { dirname, join } from 'node:path';
import { randomUUID } from 'node:crypto';
import { isDeepStrictEqual } from 'node:util';
import {
  existsSync, lstatSync, mkdirSync, readFileSync, rmSync, unwatchFile, watchFile, writeFileSync,
} from 'node:fs';
import { Sequencer } from 'vs/base/common/async.js';
import { URI } from 'vs/base/common/uri.js';
import { parse, parseTree, createScanner, SyntaxKind, findNodeAtLocation } from 'vs/base/common/json.js';
import { applyEdits, setProperty } from 'vs/base/common/jsonEdit.js';
import { guessIndentation } from 'vs/editor/common/model/indentationGuesser.js';
import { OVERRIDE_PROPERTY_REGEX, overrideIdentifiersFromKey } from 'vs/platform/configuration/common/configurationRegistry.js';
import { ConfigurationModelParser } from 'vs/platform/configuration/common/configurationModels.js';
import { NullLogService } from 'vs/platform/log/common/log.js';
import { ConfigurationTarget } from 'vs/platform/configuration/common/configuration.js';
import { allowedSettings, forFolder, isPersonal } from './setting-scopes.mjs';
import { folderFiles, named, newFile, readStandalone, standalone, standaloneSettings } from './standalone-settings.mjs';
import { isElsewhere, isLocal } from './remote/settings.mjs';
import { renewed } from './old-settings.mjs';
import { replaceFileSync } from './replace-file.mjs';
import { keyOf } from './texts.mjs';
import { say } from './words.mjs';
import { allFolders, containingFolder, hasWorkspace, isMulti, isOnDisk } from './workspace.mjs';
import applicationKeys from './application-settings.json' with { type: 'json' };

const EVERYWHERE = 'workbench.settings.applyToAllProfiles';

function model(raw) {
  const parser = new ConfigurationModelParser('settings', new NullLogService());
  parser.parseRaw(raw);
  return parser.configurationModel;
}

// What can be read of a file, and whether it has a mistake.
const readable = path => understand(existsSync(path) ? readFileSync(path, 'utf8') : '', path);

function understand(text, path) {
  const errors = [];
  const raw = parse(text.replace(/^\uFEFF/, '').trim() || '{}', errors, { allowTrailingComma: true });
  const error = new Error('Invalid JSONC object in ' + path);
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) throw error;
  return { raw, text, error: errors.length ? error : undefined };
}

function valid(text, path) {
  const { raw, error } = understand(text, path);
  if (error) throw error;
  return { raw, text };
}

const read = path => valid(existsSync(path) ? readFileSync(path, 'utf8') : '', path);

// New lines get the indentation of the others.
export function indentation(text) {
  const lines = text.split(/\r\n|\r|\n/);
  return guessIndentation({
    getLineCount: () => lines.length,
    getLineContent: line => lines[line - 1],
    getLineLength: line => lines[line - 1].length,
    getLineCharCode: (line, at) => lines[line - 1].charCodeAt(at),
  }, 4, true);
}

// Delete the property and one separator, leaving surrounding comments in
// place even for the last setting in an object.
function removal(text, path) {
  const node = findNodeAtLocation(parseTree(text), path).parent;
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

function comments(text) {
  const scanner = createScanner(text);
  let count = 0;
  for (let kind; (kind = scanner.scan()) !== SyntaxKind.EOF;) {
    if ([SyntaxKind.LineCommentTrivia, SyntaxKind.BlockCommentTrivia].includes(kind)) count++;
  }
  return count;
}

export function without(text, path, options) {
  if (!findNodeAtLocation(parseTree(text), path)) return text;
  const short = applyEdits(text, setProperty(text, path, undefined, options));
  // Code - OSS also removes the comments before and behind it.
  return comments(short) === comments(text) ? short : applyEdits(text, removal(text, path));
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
export function documentSettings({ defaults, policy, userLocal, userRemote, workspace, folders }, { path, languageId, notebook }) {
  // A cell is where its notebook is.
  const file = notebook ? keyOf(notebook.uri) : path;
  const folder = file && containingFolder(folders.map(([uri, model]) => ({ uri, model })), file);
  const found = defaults.merge(userLocal, ...(userRemote ? [userRemote] : []), workspace, ...(folder ? [folder.model] : [])).override(languageId);
  if (!policy?.keys.length) return found;
  const fixed = found.merge();
  for (const key of policy.keys) fixed.setValue(key, policy.getValue(key));
  return fixed;
}

const targets = new Map([[ConfigurationTarget.USER, say('User Settings')], [ConfigurationTarget.WORKSPACE, say('Workspace Settings')],
  [ConfigurationTarget.WORKSPACE_FOLDER, say('Folder Settings')]]);

export function createSettings(workspace, dataDir, defaults, { scopeOf, exists, userFile, userTasks }, report, mode = { trusted: true }) {
  const sharedFile = join(dataDir, 'settings.json');
  const ownFile = userFile || sharedFile;
  const ownKeys = () => Object.keys(defaults).filter(key => ['application', 'application-machine'].includes(scopeOf(key)));
  const always = new Set([...applicationKeys, EVERYWHERE, ...ownKeys()]);
  let everywhere = always;
  const file = workspace.configuration?.fsPath;
  let folders;
  const folderSettings = folder => join(folder.uri.fsPath, '.vscode', 'settings.json');
  // A plain folder supplies workspace settings. A saved workspace supplies
  // its own settings plus one resource-specific layer per folder. In
  // Restricted Mode nobody reads or writes them.
  const paths = new Map(), others = new Map();
  function bindPaths() {
    folders = isMulti(workspace) ? allFolders(workspace) : [];
    const own = folders.filter(isOnDisk);
    paths.clear();
    others.clear();
    if (userTasks) others.set('userLocal', new Map([['tasks', userTasks]]));
    paths.set('userLocal', ownFile);
    if (ownFile !== sharedFile) paths.set('application', sharedFile);
    if (!(mode.trusted || ((mode.folders || mode.layout) && mode.granted))) return;
    const only = folders.length ? undefined : workspace.folders[0];
    for (const folder of own) others.set(folder.index, folderFiles(folder));
    if (only) others.set('workspace', folderFiles(only));
    if (file) paths.set('workspace', file);
    else if (only) paths.set('workspace', folderSettings(only));
    for (const folder of own) paths.set(folder.index, folderSettings(folder));
  }
  bindPaths();
  const empty = model({});
  const configuration = {
    defaults: model(defaults), policy: empty, application: empty, userRemote: empty,
    workspace: empty, userLocal: empty, folders: folders.map(folder => [folder.uri, empty]), configurationScopes: [],
  };
  const previous = {};
  // The window reads what an administrator fixes.
  fix(JSON.parse(process.env.CODE_GPUI_POLICIES || '{}'));
  delete process.env.CODE_GPUI_POLICIES;
  function fix(values) { configuration.policy = model(previous.policy = values); }
  let api, onChange, isDirty = () => false;
  // The files on the computer that has the folder, as soon as it is there.
  let far, isOver = false;
  const farTurns = new Sequencer();

  // While somebody looks for the reason of a problem, own settings can be off.
  const plain = process.env.CODE_GPUI_PLAIN_SETTINGS === '1';
  function sound(path, { raw, error } = readable(path)) {
    if (error) report(error);
    return raw;
  }
  function load(scope, get = sound) {
    const path = paths.get(scope);
    let data = plain && ['userLocal', 'application'].includes(scope) ? {} : get(path);
    if (scope === 'userLocal' && paths.has('application')) {
      const shared = get(sharedFile);
      const chosen = Array.isArray(shared[EVERYWHERE]) ? shared[EVERYWHERE] : [];
      everywhere = new Set([...always, ...chosen]);
      if (!plain) data = profileSettings(data, shared, everywhere);
    }
    let raw = scope === 'workspace' && file ? data.settings ?? {} : data;
    if (typeof raw !== 'object' || Array.isArray(raw)) throw new Error('Invalid settings object in ' + path);
    raw = renewed(raw);
    if (scope === 'userLocal' && mode.remote !== undefined) raw = allowedSettings(raw, scopeOf, isLocal);
    if (scope !== 'userLocal') raw = allowedSettings(raw, scopeOf, typeof scope === 'number' ? forFolder : kind => !isPersonal(kind));
    if (scope === 'workspace' && file) raw = { ...raw, ...named('launch', data.launch), ...named('tasks', data.tasks) };
    raw = { ...raw, ...readStandalone(others.get(scope) ?? []) };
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
    if (far?.has(scope)) return refreshFar(scope);
    if (scope === 'application') scope = 'userLocal';
    const old = previous[scope];
    load(scope);
    await publish([[old, previous[scope]]]);
  }

  /**
   * The same for a file of the other computer. One after the other, because
   * whoever writes a setting may go on only when all extensions know it.
   */
  const refreshFar = scope => farTurns.queue(() => readFar(scope));

  async function readFar(scope) {
    // The folder can have gone meanwhile.
    if (!far.has(scope)) return;
    const path = far.path(scope), old = previous[scope];
    const [text, ...more] = await Promise.all([far.read(path), ...far.kinds(scope).map(async kind => standaloneSettings(kind, await far.read(far.path(scope, kind))))]);
    const isFolder = typeof scope === 'number';
    const data = sound(path, understand(text, far.label(path))), isShared = far.isShared(scope);
    const own = isShared ? data.settings ?? {} : data;
    if (typeof own !== 'object' || Array.isArray(own)) throw new Error('Invalid settings object in ' + far.label(path));
    if (isShared) more.push(named('launch', data.launch), named('tasks', data.tasks));
    const all = renewed(own), isMachine = scope === 'userRemote';
    const raw = Object.assign(allowedSettings(all, scopeOf, isMachine ? isElsewhere : isFolder ? forFolder : kind => !isPersonal(kind)), isMachine && far.proxy(all), ...more);
    previous[scope] = raw;
    if (isFolder) configuration.folders[scope] = [far.folders.find(({ index }) => index === scope).uri, model(raw)];
    else configuration[scope] = model(raw);
    await publish([[old, raw]]);
  }

  function loadAll() {
    // A file with a mistake doesn't stop the others.
    const careful = path => {
      try { return sound(path); } catch (error) { report(error); return {}; }
    };
    for (const scope of paths.keys()) {
      if (scope === 'application') continue;
      try { load(scope, careful); } catch (error) { report(error); }
    }
  }
  loadAll();

  const listeners = new Map();
  function stop() {
    for (const [path, listener] of listeners) unwatchFile(path, listener);
    listeners.clear();
  }
  function watch() {
    const files = [...others].flatMap(([scope, files]) => [...files.values()].map(path => [scope, path]));
    for (const [scope, path] of [...paths, ...files]) {
      const listener = (now, before) => {
        // Node also calls once for a file that isn't there.
        if (!now.mtimeMs && !before.mtimeMs) return;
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
    // These come again by themselves.
    for (const { uri, index } of far?.folders ?? []) {
      before.set(uri.toString(), previous[index]);
      delete previous[index];
    }
    if (far?.has('workspace')) {
      before.set('workspace', previous.workspace);
      delete previous.workspace;
    }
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
    const folder = resource?.scheme === 'file' ? containingFolder(workspace.folders, resource.fsPath) : resource && far?.around(resource);
    const several = folders.length > 0 || !!far?.folders.length;
    // Only explicit Global updates may modify the user file. For an omitted
    // target mirror MainThreadConfiguration's workspace / resource distinction.
    if (target == null && resource && several && ['resource', 'language-overridable'].includes(scopeOf(key))) {
      target = ConfigurationTarget.WORKSPACE_FOLDER;
    }
    // Without a workspace, only the user file is left.
    const shown = hasWorkspace(workspace) || !!(mode.folder || mode.layout || mode.folders?.length);
    if (target == null && !shown) target = ConfigurationTarget.USER;
    target ??= ConfigurationTarget.WORKSPACE;
    const alone = standalone(key);
    const refuse = reason => { throw new Error('Unable to write ' + reason); };
    if (Object.hasOwn(previous.policy, key)) refuse(`${key} because it is configured in system policy.`);
    check();
    let scope = 'workspace';
    // This allowlist is a separate user opt-in. A provider must not be
    // able to enroll itself via workspace.getConfiguration().update().
    if (target === ConfigurationTarget.USER && key === 'http.proxyKerberosAllowedProxies' && value !== undefined) {
      throw new Error('Set allowed Kerberos proxies directly in user settings.');
    }
    if (target === ConfigurationTarget.USER) {
      scope = paths.has('application') && everywhere.has(key) ? 'application' : 'userLocal';
    }
    else if (target === ConfigurationTarget.WORKSPACE_FOLDER && several) scope = folder.index;
    // The file of a workspace has everything in one place.
    const shared = scope === 'workspace' && (!!file || !!far?.isShared(scope));
    if (scope === 'userLocal' && far?.has('userRemote') && !alone && (!isLocal(scopeOf(key)) || Object.hasOwn(previous.userRemote ?? {}, key))) scope = 'userRemote';
    const isFar = !!far?.has(scope);
    const path = isFar ? far.path(scope, shared ? undefined : alone?.[0]) : alone && !shared ? others.get(scope)?.get(alone[0]) : paths.get(scope);
    if (!path && !(mode.trusted || mode.granted)) throw new Error('The settings of a workspace can\'t change in Restricted Mode.');
    if (!path) throw new Error('Save the workspace to a file first.');
    if (shared && !isFar && !existsSync(file)) throw new Error('Missing workspace file');
    const what = alone ? alone[0] + ' configuration file' : targets.get(target).toLowerCase();
    if (isDirty(isFar ? far.label(path) : path)) refuse(`into ${what} because the file has unsaved changes. Please save it first and then try again.`);
    let current;
    try { current = isFar ? valid(await far.read(path), far.label(path)) : read(path); } catch {
      refuse(`into ${what}. Please open it to correct errors/warnings in it and try again.`);
    }
    const { text, raw } = current;
    if (shared && !text) throw new Error('Missing workspace file');
    const values = shared ? raw.settings : raw;
    const language = overrides?.overrideIdentifier;
    const section = '[' + language + ']';
    const override = !alone && language && (scopeToLanguage ?? Object.hasOwn(values?.[section] ?? {}, key));
    if (override && scopeOf(key) && scopeOf(key) !== 'language-overridable') {
      refuse(`to Language Settings because ${key} is not a resource language setting.`);
    }
    const property = alone ? shared ? alone : alone.slice(1) : override ? [section, key] : [key];
    if (shared && !alone) property.unshift('settings');
    const bom = text.startsWith('\uFEFF') ? '\uFEFF' : '';
    const original = text.slice(bom.length) || (alone && !shared ? newFile(alone[0]) : '{}\n');
    const options = { ...indentation(original), eol: text.includes('\r\n') ? '\r\n' : '\n' };
    const next = !property.length ? JSON.stringify(value ?? {}, null, options.insertSpaces ? options.tabSize : '\t')
      : value === undefined ? without(original, property, options)
      : applyEdits(original, setProperty(original, property, value, options));
    if (next === original) return;
    const updated = bom + next;
    if (isFar) {
      valid(updated, far.label(path));
      if (await far.read(path) !== text) throw new Error('Settings changed during update');
      await far.write(path, updated);
      return refreshFar(scope);
    }
    mkdirSync(dirname(path), { recursive: true });
    const stat = lstatSync(path, { throwIfNoEntry: false });
    if (stat && !stat.isFile()) throw new Error('Settings path must be a regular file');
    const temp = path + '.' + randomUUID();
    writeFileSync(temp, updated, { flag: 'wx', mode: stat?.mode ?? 0o600 });
    try {
      read(temp); // Never replace a settings file with invalid JSONC.
      if (read(path).text !== text) throw new Error('Settings changed during update');
      replaceFileSync(temp, path);
    } finally {
      rmSync(temp, { force: true });
    }
    await refresh(scope);

    // What VS Code refuses, in its words.
    function check() {
      const kind = scopeOf(key), place = targets.get(target);
      if (!place) throw new Error('Invalid configuration target');
      if (alone) {
        if (target === ConfigurationTarget.USER && alone[0] !== 'tasks') {
          refuse(`to User Settings because ${key} does not support for global scope.`);
        }
      } else if (value !== undefined && !exists(key) && !OVERRIDE_PROPERTY_REGEX.test(key)) {
        refuse(`to ${place} because ${key} is not a registered configuration.`);
      }
      if (target === ConfigurationTarget.USER) return;
      if (!shown) refuse(`to ${place} because no workspace is opened. Please open a workspace first and try again.`);
      if (!alone && isPersonal(kind) && target === ConfigurationTarget.WORKSPACE) {
        refuse(key + ' to Workspace Settings. This setting can be written only into User settings.');
      }
      if (target !== ConfigurationTarget.WORKSPACE_FOLDER) return;
      if (!folder) refuse('to Folder Settings because no resource is provided.');
      if (!alone && kind && !forFolder(kind)) {
        refuse(`to Folder Settings because ${key} does not support the folder resource scope.`);
      }
    }
  }
  return {
    configuration, rebind,
    stop() {
      isOver = true;
      stop();
    },
    start(proxy, changed, dirty) {
      api = proxy;
      onChange = changed;
      isDirty = dirty;
      watch();
    },
    service: {
      $updateConfigurationOption: update,
      $removeConfigurationOption: (target, key, overrides, language) => update(target, key, undefined, overrides, language),
    },
    async setPolicies({ values }) {
      const old = previous.policy;
      fix(values);
      await publish([[old, values]]);
    },
    /** Extensions that came later have settings of their own, and maybe other defaults. */
    async extend(next) {
      const before = snapshot(), old = defaults;
      defaults = next;
      configuration.defaults = model(next);
      for (const key of ownKeys()) always.add(key);
      // What a file with a mistake said before stays.
      for (const scope of paths.keys()) if (scope !== 'application') try { load(scope, path => readable(path).raw); } catch { /* It was reported before. */ }
      const after = snapshot();
      await publish([[old, next], ...[...after.keys()].map(scope => [before.get(scope), after.get(scope)])]);
    },
    userFile: paths.get('userLocal'),
    /** There is a connection to the files of the other computer. */
    /** Whether some of the files have come from another place than this disk. */
    isFar: () => far !== undefined,
    async reach(files) {
      far?.stop();
      far = files;
      // The connection ends in the middle of a read, too.
      const again = scope => refreshFar(scope).catch(error => { if (!isOver) report(error); });
      await Promise.all(far.scopes().map(again));
      far.follow(again);
    },
    refreshUser: () => refresh('userLocal'),
    /** The window has written settings. The files are only looked at from time to time. */
    async reread() {
      const before = snapshot();
      const strict = path => {
        const { raw, error } = readable(path);
        if (error) throw error;
        return raw;
      };
      for (const scope of paths.keys()) {
        if (scope === 'application' || far?.has(scope)) continue;
        try { load(scope, strict); } catch { /* It is reported when somebody looks at the file. */ }
      }
      await publish([...snapshot()].map(([scope, raw]) => [before.get(scope), raw]));
    },
  };
}
