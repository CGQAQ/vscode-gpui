// Files that are only in memory. `drawer:` can be changed and searched,
// `glass:` can't, and nobody provides `nobody:`.
const vscode = require('vscode');
const { posix } = require('node:path');
const { FileType, FileChangeType, FileSystemError, Range, Uri, workspace, window } = vscode;

const FILES = {
  '/': null,
  '/notes': null, '/notes/today.txt': 'Milk\nBread\n', '/notes/later.txt': 'Paint\n',
  '/.vscode': null, '/.vscode/settings.json': '{ "drawers.label": "oak", "editor.tabSize": 3 }\n',
  '/read me.md': '# Drawers\n',
};

/** `copies` counts what the extension copies by itself, if it can. */
function drawers(readonly, copies) {
  const changed = new vscode.EventEmitter(), all = new Map(), watched = [];
  const asked = [];
  let clock = 1000;
  const key = uri => uri.authority + uri.path;
  const make = text => ({ text: text === null ? null : Buffer.from(text), time: ++clock });
  function at(uri) {
    // Each drawer starts with the same files.
    if (!all.has(uri.authority + '/')) for (const [path, text] of Object.entries(FILES)) all.set(uri.authority + path, make(text));
    return all.get(key(uri));
  }
  function find(uri) {
    asked.push(uri.toString());
    const entry = at(uri);
    if (!entry) throw FileSystemError.FileNotFound(uri);
    return entry;
  }
  const parent = uri => uri.with({ path: posix.dirname(uri.path) });
  const tell = (...changes) => changed.fire(changes.map(([type, uri]) => ({ type, uri })));
  return {
    readonly, asked, watched, onDidChangeFile: changed.event,
    watch(uri, options) {
      const entry = { uri: uri.toString(), ...options };
      watched.push(entry);
      return new vscode.Disposable(() => watched.splice(watched.indexOf(entry), 1));
    },
    stat(uri) {
      const { text, time } = find(uri);
      const permissions = uri.path.endsWith('.lock') ? vscode.FilePermission.Readonly : undefined;
      return { type: text ? FileType.File : FileType.Directory, ctime: 1, mtime: time, size: text?.length ?? 0, permissions };
    },
    readDirectory(uri) {
      if (find(uri).text) throw FileSystemError.FileNotADirectory(uri);
      const start = key(uri).replace(/\/?$/, '/');
      return [...all].filter(([name]) => name.startsWith(start) && name.length > start.length && !name.slice(start.length).includes('/'))
        .map(([name, { text }]) => [name.slice(start.length), text ? FileType.File : FileType.Directory]);
    },
    readFile(uri) {
      const { text } = find(uri);
      if (!text) throw FileSystemError.FileIsADirectory(uri);
      return new Uint8Array(text);
    },
    writeFile(uri, text, { create, overwrite }) {
      const old = at(uri);
      find(parent(uri));
      if (!old && !create) throw FileSystemError.FileNotFound(uri);
      if (old && create && !overwrite) throw FileSystemError.FileExists(uri);
      all.set(key(uri), { text: Buffer.from(text), time: ++clock });
      tell(...old ? [] : [[FileChangeType.Created, uri]], [FileChangeType.Changed, uri]);
    },
    createDirectory(uri) {
      if (at(uri)) throw FileSystemError.FileExists(uri);
      find(parent(uri));
      all.set(key(uri), make(null));
      tell([FileChangeType.Created, uri]);
    },
    delete(uri) {
      find(uri);
      for (const name of [...all.keys()]) if (name === key(uri) || name.startsWith(key(uri) + '/')) all.delete(name);
      tell([FileChangeType.Deleted, uri]);
    },
    rename(from, to, { overwrite }) {
      find(from);
      if (at(to) && !overwrite) throw FileSystemError.FileExists(to);
      for (const [name, entry] of [...all]) if (name === key(from) || name.startsWith(key(from) + '/')) {
        all.delete(name);
        all.set(key(to) + name.slice(key(from).length), entry);
      }
      tell([FileChangeType.Deleted, from], [FileChangeType.Created, to]);
    },
    ...copies && {
      copy(from, to) {
        copies.push([from, to].map(String));
        for (const [name, { text }] of [...all]) if (name === key(from) || name.startsWith(key(from) + '/')) {
          all.set(key(to) + name.slice(key(from).length), { text, time: ++clock });
        }
        tell([FileChangeType.Created, to]);
      },
    },
    /** Every file in a folder with its text. */
    below(folder) {
      find(folder);
      const start = key(folder).replace(/\/?$/, '/');
      return [...all].filter(([name, { text }]) => text && name.startsWith(start))
        .map(([name, { text }]) => [folder.with({ path: name.slice(folder.authority.length) }), text.toString()]);
    },
    /** Something changes that nobody in the window has done. */
    put(uri, text) {
      const old = at(uri);
      all.set(key(uri), make(text));
      tell([old ? FileChangeType.Changed : FileChangeType.Created, uri]);
    },
  };
}

/** Finds everything, and leaves it to the editor to pass over what a search leaves out. */
const searches = files => ({
  provideFileSearchResults: (_, { folder }) => files.below(folder).map(([uri]) => uri),
  provideTextSearchResults({ pattern, isRegExp, isCaseSensitive }, { folder }, progress) {
    if (pattern === 'stuck') throw new Error('This drawer is stuck.');
    const sought = new RegExp(isRegExp ? pattern : pattern.replace(/[^\w\s]/g, '\\$&'), isCaseSensitive ? 'g' : 'gi');
    for (const [uri, text] of files.below(folder)) for (const [line, words] of text.split('\n').entries()) {
      const found = [...words.matchAll(sought)].map(({ index, 0: { length } }) => [index, index + length]);
      if (!found.length) continue;
      progress.report({ uri, ranges: found.map(([from, to]) => new Range(line, from, line, to)),
        preview: { text: words, matches: found.map(([from, to]) => new Range(0, from, 0, to)) } });
    }
    return { limitHit: false };
  },
});

exports.activate = context => {
  const copies = [];
  const schemes = { drawer: drawers(false), glass: drawers(true), chest: drawers(false, copies) };
  let registered = [];
  const bring = () => {
    registered = Object.entries(schemes).map(([scheme, files]) => workspace.registerFileSystemProvider(scheme, files, { isReadonly: files.readonly && new vscode.MarkdownString('Look, but don\'t touch.'), isCaseSensitive: true }));
    registered.push(workspace.registerFileSearchProvider('drawer', searches(schemes.drawer)), workspace.registerTextSearchProvider('drawer', searches(schemes.drawer)));
  };
  const leave = () => registered.splice(0).forEach(one => one.dispose());
  bring();
  const command = (name, run) => context.subscriptions.push(vscode.commands.registerCommand('drawers.' + name, run));
  const says = value => void window.showInformationMessage(typeof value === 'string' ? value : JSON.stringify(value));
  command('look', () => says({
    name: workspace.name, trusted: workspace.isTrusted, folders: workspace.workspaceFolders?.map(({ uri, name, index }) => [uri.toString(), name, index]),
    label: workspace.getConfiguration('drawers').get('label'), copies,
    labels: workspace.workspaceFolders?.map(({ uri }) => workspace.getConfiguration('drawers', uri).get('label')), state: context.workspaceState.get('seen'),
    open: workspace.textDocuments.map(doc => doc.uri.toString()), watched: schemes.drawer.watched,
  }));
  command('open', (address = 'drawer:/', options) => vscode.commands.executeCommand('vscode.openFolder', Uri.parse(address, true), options));
  command('add', (address = 'drawer://second/notes', name) => says(String(workspace.updateWorkspaceFolders(workspace.workspaceFolders?.length ?? 0, 0, { uri: Uri.parse(address, true), name }))));
  command('change', (address = 'drawer:/notes/today.txt', text = 'Milk\nBread\nJam\n') => {
    const uri = Uri.parse(address, true);
    schemes[uri.scheme].put(uri, text);
  });
  command('label', async (address, label) => {
    const uri = Uri.parse(address, true);
    says(await workspace.getConfiguration('drawers', uri).update('label', label, vscode.ConfigurationTarget.WorkspaceFolder).then(() => 'done', error => error.message));
  });
  command('find', async (pattern = '**/*.txt') => says((await workspace.findFiles(pattern)).map(String).sort()));
  command('leave', leave);
  command('return', bring);
  context.subscriptions.push(workspace.onDidChangeWorkspaceFolders(({ added, removed }) => says({ added: added.map(({ uri }) => uri.toString()), removed: removed.map(({ uri }) => uri.toString()) })));
  context.subscriptions.push({ dispose: leave });
};
