const { workspace: w, window, commands, Uri, ConfigurationTarget } = require('vscode');

exports.activate = context => {
  const channel = window.createOutputChannel('Live Roots');
  const register = (id, fn) => context.subscriptions.push(commands.registerCommand('fixture.roots.' + id, fn));
  const paths = entries => entries.map(folder => folder.uri.fsPath);
  const folders = () => w.workspaceFolders.map(({ uri, name, index }) => ({ path: uri.fsPath, name, index }));
  const config = uri => w.getConfiguration('roots', uri);
  const values = () => [config().get('value'), ...w.workspaceFolders.map(folder => config(folder.uri).get('value'))];
  const message = value => window.showInformationMessage(JSON.stringify(value));
  const initial = w.workspaceFolders[0];
  const locations = [], files = [], changes = [];
  let chained, accepted, trusts = 0;
  function log(event, added = [], removed = []) {
    channel.appendLine(JSON.stringify({ event, folders: folders(), added: paths(added), removed: paths(removed) }));
  }
  function rename(index = 0, name = 'Renamed') {
    return w.updateWorkspaceFolders(index, 1, { uri: w.workspaceFolders[index].uri, name });
  }
  const watcher = w.createFileSystemWatcher('**/*.watch');
  context.subscriptions.push(channel, watcher,
    watcher.onDidCreate(uri => files.push(uri.fsPath)),
    w.onDidChangeWorkspaceTrustedFolders(() => trusts++),
    w.onDidChangeWorkspaceFolderLocations(e => locations.push(...paths(e.workspaceFolders))),
    w.onDidChangeWorkspaceFolders(e => {
      changes.push(values());
      log('change', e.added, e.removed);
      if (chained) {
        chained = false;
        accepted = rename();
      }
    }));
  register('setup', () => log('ready'));
  register('add', (path, name = 'Extra') => w.updateWorkspaceFolders(w.workspaceFolders.length, 0, {
    uri: path ? Uri.file(path) : Uri.joinPath(w.workspaceFolders[0].uri, 'extra'), name,
  }));
  register('rename', rename);
  register('remove', (index = w.workspaceFolders.length - 1) => w.updateWorkspaceFolders(index, 1));
  register('reverse', () => w.updateWorkspaceFolders(0, w.workspaceFolders.length, ...w.workspaceFolders.reverse()));
  register('race', () => {
    chained = true;
    message([rename(0, 'First'), rename(0, 'Second')]);
  });
  register('invalid', () => w.updateWorkspaceFolders(0, 0, { uri: Uri.parse('untitled:/project') }));
  register('write', async (index, value) => {
    await config(w.workspaceFolders[index].uri).update('value', value, ConfigurationTarget.WorkspaceFolder);
    message(values());
  });
  register('status', async (...paths) => message({
    name: w.name, file: w.workspaceFile?.fsPath, storage: context.storageUri.fsPath,
    folders: folders(), first: [initial.name, initial.index, w.workspaceFolders.includes(initial)],
    values: values(), changes, locations, files, trusts, accepted,
    trusted: await Promise.all(paths.map(path => w.isResourceTrusted(Uri.file(path)))),
    found: (await w.findFiles('**/*.js')).map(uri => uri.fsPath).sort(),
  }));
};
