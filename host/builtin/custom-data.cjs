const { readFile, stat } = require('node:fs/promises');
const { isAbsolute, relative } = require('node:path');

const limit = 4 * 1024 * 1024, most = 64;
const texts = value => Array.isArray(value) ? value.filter(item => typeof item === 'string') : [];
const inside = (folder, path) => { const way = relative(folder, path); return !way.startsWith('..') && !isAbsolute(way); };

/**
 * Names that extensions and settings add to a language, such as the tags of a
 * framework. `all` answers with the content of their files.
 */
module.exports = (v, context, language) => {
  const key = language + '.customData', changes = new v.EventEmitter();
  let content, watchers = [];

  function files() {
    const result = [];
    for (const { extensionUri, packageJSON } of v.extensions.all) {
      for (const path of texts(packageJSON?.contributes?.[language]?.customData)) {
        const uri = v.Uri.joinPath(extensionUri, path);
        if (inside(extensionUri.fsPath, uri.fsPath)) result.push(uri);
      }
    }
    const { workspaceFolders = [], workspaceFile, isTrusted } = v.workspace;
    // A folder that isn't trusted only names files of its own.
    const add = (paths, base, free) => {
      for (const path of texts(paths)) {
        const uri = isAbsolute(path) ? v.Uri.file(path) : v.Uri.joinPath(base, path);
        if (free || inside(base.fsPath, uri.fsPath)) result.push(uri);
      }
    };
    for (const [i, { uri }] of workspaceFolders.entries()) {
      const values = v.workspace.getConfiguration(undefined, uri).inspect(key);
      add(values?.workspaceFolderValue, uri, isTrusted);
      if (i) continue;
      if (workspaceFile?.scheme === 'file') add(values?.workspaceValue, v.Uri.joinPath(workspaceFile, '..'), isTrusted);
      else if (!values?.workspaceFolderValue) add(values?.workspaceValue, uri, isTrusted);
      add(values?.globalValue, uri, true);
    }
    return [...new Map(result.filter(uri => uri.scheme === 'file').map(uri => [uri.toString(), uri])).values()].slice(0, most);
  }

  function forget() {
    content = undefined;
    for (const watcher of watchers.splice(0)) watcher.dispose();
    changes.fire();
  }
  async function read(uri) {
    try {
      const { size } = await stat(uri.fsPath);
      if (size <= limit) return await readFile(uri.fsPath, 'utf8');
    } catch { /* It can come later. */ }
  }
  function load() {
    const list = files();
    watchers = list.map(uri => {
      const watcher = v.workspace.createFileSystemWatcher(new v.RelativePattern(v.Uri.joinPath(uri, '..'), uri.path.split('/').at(-1)));
      for (const event of [watcher.onDidChange, watcher.onDidCreate, watcher.onDidDelete]) event(forget);
      return watcher;
    });
    return Promise.all(list.map(read)).then(all => all.filter(text => text !== undefined));
  }
  context.subscriptions.push(changes, { dispose() { for (const watcher of watchers) watcher.dispose(); } },
    v.extensions.onDidChange(forget), v.workspace.onDidChangeWorkspaceFolders(forget), v.workspace.onDidGrantWorkspaceTrust(forget),
    v.workspace.onDidChangeConfiguration(event => { if (event.affectsConfiguration(key)) forget(); }));
  return { onDidChange: changes.event, all: () => content ??= load() };
};
