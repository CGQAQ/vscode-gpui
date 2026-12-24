// Runs what a test sends, with a file system in memory and the names of all
// events about files and documents.
const v = require('vscode');
const { posix } = require('node:path');

const { FileType, FileSystemError } = v;
class Memory {
  entries = new Map([['/', null]]);
  changes = new v.EventEmitter();
  onDidChangeFile = this.changes.event;
  watch() { return { dispose() {} }; }
  get(uri) {
    const key = this.key(uri);
    if (key === undefined) throw FileSystemError.FileNotFound(uri);
    return this.entries.get(key);
  }
  key(uri) { return [...this.entries.keys()].find(path => path.toLowerCase() === uri.path.toLowerCase()); }
  stat(uri) {
    const data = this.get(uri);
    return { type: data ? FileType.File : FileType.Directory, ctime: 1, mtime: 2, size: data?.length ?? 0 };
  }
  readDirectory(uri) {
    return [...this.entries].filter(([path]) => path !== '/' && posix.dirname(path) === uri.path)
      .map(([path, data]) => [posix.basename(path), data ? FileType.File : FileType.Directory]);
  }
  createDirectory(uri) { this.entries.set(uri.path, null); }
  readFile(uri) { return this.get(uri); }
  writeFile(uri, data, { create, overwrite }) {
    const key = this.key(uri);
    if (key === undefined && !create) throw FileSystemError.FileNotFound(uri);
    if (key !== undefined && !overwrite) throw FileSystemError.FileExists(uri);
    this.entries.set(key ?? uri.path, data);
  }
  delete(uri) {
    this.get(uri);
    for (const path of this.entries.keys()) if (path === uri.path || path.startsWith(uri.path + '/')) this.entries.delete(path);
  }
  rename(from, to) {
    this.get(from);
    for (const [path, data] of [...this.entries]) {
      if (path !== from.path && !path.startsWith(from.path + '/')) continue;
      this.entries.delete(path);
      this.entries.set(to.path + path.slice(from.path.length), data);
    }
  }
}

exports.activate = context => {
  const memory = new Memory(), log = [];
  const name = uri => posix.basename(uri.path);
  const { workspace } = v;
  for (const kind of ['Create', 'Delete']) {
    workspace['onWill' + kind + 'Files'](e => log.push('will ' + kind.toLowerCase() + ' ' + e.files.map(name)));
    workspace['onDid' + kind + 'Files'](e => log.push('did ' + kind.toLowerCase() + ' ' + e.files.map(name)));
  }
  const pairs = files => files.map(({ oldUri, newUri }) => name(oldUri) + '>' + name(newUri));
  workspace.onWillRenameFiles(e => log.push('will move ' + pairs(e.files)));
  workspace.onDidRenameFiles(e => log.push('did move ' + pairs(e.files)));
  workspace.onDidOpenTextDocument(e => log.push('open ' + name(e.uri)));
  workspace.onDidCloseTextDocument(e => log.push('close ' + name(e.uri)));
  context.subscriptions.push(workspace.registerFileSystemProvider('mem', memory),
    v.commands.registerCommand('test.files', async (body, ...args) => {
      const run = new (Object.getPrototypeOf(async () => {}).constructor)('v', 'memory', 'log', 'args', body);
      let value;
      try { value = await run(v, memory, log, args) ?? null; } catch (error) { value = { error: error.code ?? error.message }; }
      v.window.showInformationMessage(JSON.stringify({ value, log: log.splice(0) }));
    }));
};
