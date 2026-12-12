import { dirname, join } from 'node:path';
import { randomUUID } from 'node:crypto';
import { isDeepStrictEqual } from 'node:util';
import {
  existsSync, lstatSync, mkdirSync, readFileSync, renameSync, rmSync, watchFile, writeFileSync,
} from 'node:fs';
import { parse, parseTree, createScanner, SyntaxKind, findNodeAtLocation } from 'vs/base/common/json.js';
import { applyEdits, setProperty } from 'vs/base/common/jsonEdit.js';
import { ConfigurationModelParser } from 'vs/platform/configuration/common/configurationModels.js';
import { NullLogService } from 'vs/platform/log/common/log.js';
import { ConfigurationTarget } from 'vs/platform/configuration/common/configuration.js';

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

export function createSettings(workspace, dataDir, defaults, report) {
  const paths = {
    userLocal: join(dataDir, 'settings.json'),
    workspace: join(workspace, '.vscode', 'settings.json'),
  };
  const empty = model({});
  const configuration = {
    defaults: model(defaults), policy: empty, application: empty, userRemote: empty,
    folders: [], configurationScopes: [],
  };
  const previous = {};
  let api, onChange;

  async function refresh(scope) {
    const { raw } = read(paths[scope]);
    const old = previous[scope] ?? {};
    const keys = [...new Set([...Object.keys(old), ...Object.keys(raw)])]
      .filter(key => !isDeepStrictEqual(raw[key], old[key]));
    previous[scope] = raw;
    configuration[scope] = model(raw);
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
  for (const scope of Object.keys(paths)) {
    configuration[scope] = empty;
    refresh(scope).catch(report);
  }

  async function update(target, key, value, overrides, scopeToLanguage) {
    const scope = target === ConfigurationTarget.USER || (target == null && !Object.hasOwn(previous.workspace ?? {}, key))
      ? 'userLocal' : 'workspace';
    const path = paths[scope];
    const { text } = read(path);
    const language = scopeToLanguage && overrides?.overrideIdentifier;
    const property = language ? ['[' + language + ']', key] : [key];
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
    start(proxy, refreshMenus) {
      onChange = refreshMenus;
      api = proxy;
      for (const [scope, path] of Object.entries(paths)) {
        watchFile(path, { persistent: false, interval: 350 }, () => refresh(scope).catch(report));
      }
    },
    service: {
      $updateConfigurationOption: update,
      $removeConfigurationOption: (target, key, overrides, language) => update(target, key, undefined, overrides, language),
    },
  };
}
