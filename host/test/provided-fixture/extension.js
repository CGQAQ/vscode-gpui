// Files that are only in memory. `drawer:` can be changed, `glass:` can't,
// and nobody provides `nobody:`.
const vscode = require('vscode');
const { posix } = require('node:path');
const { FileType, FileChangeType, FileSystemError, Uri, workspace, window } = vscode;

const FILES = {
  '/': null,
  '/notes': null, '/notes/today.txt': 'Milk\nBread\n', '/notes/later.txt': 'Paint\n',
  '/.vscode': null, '/.vscode/settings.json': '{ "drawers.label": "oak", "editor.tabSize": 3 }\n',
  '/read me.md': '# Drawers\n',
};

function drawers(readonly) {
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
      return { type: text ? FileType.File : FileType.Directory, ctime: 1, mtime: time, size: text?.length ?? 0 };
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
      return text;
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
    /** Something changes that nobody in the window has done. */
    put(uri, text) {
      const old = at(uri);
      all.set(key(uri), make(text));
      tell([old ? FileChangeType.Changed : FileChangeType.Created, uri]);
    },
  };
}

exports.activate = context => {
  const schemes = { drawer: drawers(false), glass: drawers(true) };
  let registered = [];
  const bring = () => {
    registered = Object.entries(schemes).map(([scheme, files]) => workspace.registerFileSystemProvider(scheme, files, { isReadonly: files.readonly, isCaseSensitive: true }));
  };
  const leave = () => registered.splice(0).forEach(one => one.dispose());
  bring();
  const command = (name, run) => context.subscriptions.push(vscode.commands.registerCommand('drawers.' + name, run));
  const says = value => void window.showInformationMessage(typeof value === 'string' ? value : JSON.stringify(value));
  command('look', () => says({
    name: workspace.name, trusted: workspace.isTrusted, folders: workspace.workspaceFolders?.map(({ uri, name, index }) => [uri.toString(), name, index]),
    label: workspace.getConfiguration('drawers').get('label'), state: context.workspaceState.get('seen'),
    open: workspace.textDocuments.map(doc => doc.uri.toString()), watched: schemes.drawer.watched,
  }));
  command('open', (address = 'drawer:/', options) => vscode.commands.executeCommand('vscode.openFolder', Uri.parse(address, true), options));
  command('add', (address = 'drawer://second/notes', name) => says(String(workspace.updateWorkspaceFolders(workspace.workspaceFolders?.length ?? 0, 0, { uri: Uri.parse(address, true), name }))));
  command('change', (address = 'drawer:/notes/today.txt', text = 'Milk\nBread\nJam\n') => {
    const uri = Uri.parse(address, true);
    schemes[uri.scheme].put(uri, text);
  });
  command('leave', leave);
  command('return', bring);
  context.subscriptions.push(workspace.onDidChangeWorkspaceFolders(({ added, removed }) => says({ added: added.map(({ uri }) => uri.toString()), removed: removed.map(({ uri }) => uri.toString()) })));
  context.subscriptions.push({ dispose: leave });
};
