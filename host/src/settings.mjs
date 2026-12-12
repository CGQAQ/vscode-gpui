import { dirname, join } from 'node:path';
import { randomUUID } from 'node:crypto';
import { isDeepStrictEqual } from 'node:util';
import {
  existsSync, lstatSync, mkdirSync, readFileSync, renameSync, rmSync, watchFile, writeFileSync,
} from 'node:fs';
import { URI } from 'vs/base/common/uri.js';
import { parse, parseTree, createScanner, SyntaxKind, findNodeAtLocation } from 'vs/base/common/json.js';
import { applyEdits, setProperty } from 'vs/base/common/jsonEdit.js';
import { ConfigurationModelParser } from 'vs/platform/configuration/common/configurationModels.js';
import { NullLogService } from 'vs/platform/log/common/log.js';
import { ConfigurationTarget } from 'vs/platform/configuration/common/configuration.js';
import { containingFolder } from './workspace.mjs';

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

export function createSettings(workspace, dataDir, defaults, resourceKeys, report) {
  const file = workspace.configuration?.fsPath;
  const folders = file || workspace.folders.length > 1 ? workspace.folders : [];
  const folderSettings = folder => join(folder.uri.fsPath, '.vscode', 'settings.json');
  // A plain folder supplies workspace settings. A saved workspace supplies
  // its own settings plus one resource-specific layer per folder.
  const paths = new Map([['userLocal', join(dataDir, 'settings.json')]]);
  if (file) paths.set('workspace', file);
  else if (!folders.length) paths.set('workspace', folderSettings(workspace.folders[0]));
  for (const folder of folders) paths.set(folder.index, folderSettings(folder));
  const empty = model({});
  const configuration = {
    defaults: model(defaults), policy: empty, application: empty, userRemote: empty,
    workspace: empty, userLocal: empty, folders: folders.map(folder => [folder.uri, empty]), configurationScopes: [],
  };
  const previous = {};
  let api, onChange;

  async function refresh(scope) {
    const path = paths.get(scope);
    const data = read(path).raw;
    const raw = scope === 'workspace' && file ? data.settings ?? {} : data;
    if (typeof raw !== 'object' || Array.isArray(raw)) throw new Error('Invalid settings object in ' + path);
    const old = previous[scope] ?? {};
    const keys = [...new Set([...Object.keys(old), ...Object.keys(raw)])]
      .filter(key => !isDeepStrictEqual(raw[key], old[key]));
    previous[scope] = raw;
    if (typeof scope === 'number') configuration.folders[scope][1] = model(raw);
    else configuration[scope] = model(raw);
    if (api && keys.length) {
      const overrides = [];
      for (const key of keys) {
        for (const [, language] of key.matchAll(/\[([^\]]+)\]/g)) {
          overrides.push([language, [...new Set([...Object.keys(raw[key] ?? {}), ...Object.keys(old[key] ?? {})])]]);
        }
      }
      onChange?.();
      await api.$acceptConfigurationChanged(configuration, { keys, overrides });
    }
  }
  for (const scope of paths.keys()) refresh(scope).catch(report);

  async function update(target, key, value, overrides, scopeToLanguage) {
    const resource = URI.revive(overrides?.resource);
    const folder = resource?.scheme === 'file' ? containingFolder(folders, resource.fsPath) : undefined;
    // Only explicit Global updates may modify the user file. For an omitted
    // target mirror MainThreadConfiguration's workspace / resource distinction.
    if (target == null && resource && folders.length && resourceKeys.has(key)) {
      target = ConfigurationTarget.WORKSPACE_FOLDER;
    }
    let scope = 'workspace';
    if (target === ConfigurationTarget.USER) scope = 'userLocal';
    else if (target === ConfigurationTarget.WORKSPACE_FOLDER && folders.length) {
      if (!folder) throw new Error('Folder settings require a resource in the workspace');
      scope = folder.index;
    }
    const path = paths.get(scope);
    if (!path) throw new Error('Save the workspace to a file first.');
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
    configuration,
    start(proxy, changed) {
      api = proxy;
      onChange = changed;
      for (const [scope, path] of paths) {
        watchFile(path, { persistent: false, interval: 350 }, () => refresh(scope).catch(report));
      }
    },
    service: {
      $updateConfigurationOption: update,
      $removeConfigurationOption: (target, key, overrides, language) => update(target, key, undefined, overrides, language),
    },
  };
}
