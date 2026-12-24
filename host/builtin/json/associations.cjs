// Which schemas belong to which files: those of extensions, of lists that
// extensions name, and those from `json.schemas`.
const v = require('vscode');
const { reachable } = require('./downloads.cjs');
const { requestUrl } = require('./trusted.cjs');

const array = value => Array.isArray(value) ? value : [];
const texts = value => Array.isArray(value) && value.every(item => typeof item === 'string');
const contributions = kind => v.extensions.all.flatMap(extension =>
  array(extension.packageJSON?.contributes?.[kind]).map(item => ({ extension, item })));
const usable = uri => !/^https?:/.test(uri) || (URL.canParse(uri) && reachable(new URL(uri)));

/** `./file` is a file of the extension. */
const place = (extension, url) => url.startsWith('./') ? v.Uri.joinPath(extension.extensionUri, url).toString() : url;

function ofExtensions() {
  return contributions('jsonValidation').flatMap(({ extension, item }) => {
    const { fileMatch, url } = item ?? {};
    const patterns = typeof fileMatch === 'string' ? [fileMatch] : fileMatch;
    if (typeof url !== 'string' || !texts(patterns)) return [];
    const uri = place(extension, url);
    if (!usable(uri)) return [];
    return [{ uri, label: url, extension: extension.id,
      fileMatch: patterns.map(name => /^(%|\w+:\/\/|\/|!)/.test(name) ? name : '/' + name) }];
  });
}

const lists = () => contributions('jsonValidationRegistry')
  .filter(({ item }) => typeof item?.url === 'string').map(({ extension, item }) => v.Uri.parse(place(extension, item.url)));

async function ofLists() {
  const all = await Promise.all(lists().map(async uri => {
    try {
      const { schemas } = JSON.parse(new TextDecoder().decode(await v.workspace.fs.readFile(uri)));
      return array(schemas).filter(item => typeof item?.url === 'string' && texts(item.fileMatch))
        .map(({ url, fileMatch }) => ({ uri: url, fileMatch })).filter(({ uri }) => usable(uri));
    } catch { return []; }
  }));
  return all.flat();
}

function escaped(folder) {
  const path = folder.path.replace(/^\/[A-Z]:/, drive => drive.toLowerCase()).replace(/\/$/, '')
    .replace(/[#?]/g, c => '%' + c.charCodeAt(0).toString(16).toUpperCase());
  // The service for JSON makes a regular expression of a pattern.
  return path.replace(/[*?{}[\],\\]/g, c => '\\x' + c.charCodeAt(0).toString(16));
}

function patterns(fileMatch, folder) {
  if (!texts(fileMatch) || !folder) return texts(fileMatch) ? fileMatch : undefined;
  return fileMatch.map(name => name.replace(/^(!?)\$\{workspaceFolder\}\//, (_, not) => not + escaped(folder) + '/'));
}

/**
 * Schemas from settings. Those of a folder count for its files. A path is
 * relative to the folder of its settings, and has no meaning in your own ones.
 */
function ofSettings() {
  const result = [];
  function add(list, { scope, base, folder } = {}) {
    for (const item of array(list)) {
      if (!item || typeof item !== 'object') continue;
      const schema = item.schema && typeof item.schema === 'object' ? JSON.parse(JSON.stringify(item.schema)) : undefined;
      let uri = typeof item.url === 'string' && item.url;
      if (!uri) uri = schema && (typeof schema.id === 'string' && schema.id || 'vscode://schemas/custom/' + result.length);
      else if (base && /^[./]/.test(uri)) uri = v.Uri.joinPath(base, uri).toString();
      if (uri) result.push({ uri, schema, fileMatch: patterns(item.fileMatch, folder), folderUri: scope?.toString(), label: item.url, folder: !!base });
    }
  }
  const { workspaceFile, workspaceFolders: folders = [] } = v.workspace;
  const read = uri => v.workspace.getConfiguration('json', uri).inspect('schemas');
  const all = read(null);
  add(all?.globalValue);
  if (workspaceFile) {
    add(all?.workspaceValue, { base: v.Uri.joinPath(workspaceFile, '..') });
    for (const { uri } of folders) add(read(uri)?.workspaceFolderValue, { scope: uri, base: uri, folder: uri });
  } else if (folders.length === 1) add(all?.workspaceValue, { base: folders[0].uri, folder: folders[0].uri });
  return result;
}

module.exports = function createAssociations(context, changed) {
  let extensions, listed, settings, watchers = [], timer;
  function watch() {
    for (const watcher of watchers) watcher.dispose();
    watchers = lists().filter(uri => uri.scheme === 'file').flatMap(uri => {
      const watcher = v.workspace.createFileSystemWatcher(new v.RelativePattern(v.Uri.joinPath(uri, '..'), uri.path.split('/').at(-1)));
      return [watcher, watcher.onDidCreate(later), watcher.onDidChange(later), watcher.onDidDelete(later)];
    });
  }
  function later() {
    clearTimeout(timer);
    timer = setTimeout(() => {
      extensions = listed = undefined;
      changed();
    }, 500);
  }
  watch();
  context.subscriptions.push(
    v.extensions.onDidChange(() => {
      watch();
      later();
    }),
    { dispose() {
      clearTimeout(timer);
      for (const watcher of watchers) watcher.dispose();
    } },
  );
  const self = {
    async all() {
      listed ??= ofLists();
      return [...extensions ??= ofExtensions(), ...await listed, ...settings ??= ofSettings()];
    },
    forget() { settings = undefined; },
    /** Whether an address is among them. */
    async names(url) {
      return (await self.all()).some(({ uri }) => {
        try { return requestUrl(v.Uri.parse(uri)).href === url.href; } catch { return false; }
      });
    },
  };
  return self;
};
