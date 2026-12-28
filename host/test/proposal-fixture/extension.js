// Proposes a change of a file, as an assistant does: the right side of a
// comparison is a file of its own file system, which people can edit before
// they accept it.
const { commands, window, workspace, EventEmitter, FileSystemError, FileType, Range, Uri, TabInputTextDiff, WorkspaceEdit } = require('vscode');

const scheme = '_test_proposal';

exports.activate = context => {
  const texts = new Map(), changes = new EventEmitter(), log = [];
  const say = value => window.showInformationMessage(JSON.stringify(value));
  const command = (name, run) => commands.registerCommand('proposal.' + name, run);
  const of = path => Uri.file(path).with({ scheme });
  const read = uri => {
    const text = texts.get(uri.path);
    if (text === undefined) throw FileSystemError.FileNotFound(uri);
    return Buffer.from(text);
  };
  const document = uri => workspace.textDocuments.find(doc => doc.uri.toString() === uri.toString());
  const tabs = uri => window.tabGroups.all.flatMap(group => group.tabs)
    .filter(tab => tab.input instanceof TabInputTextDiff && tab.input.modified.toString() === uri.toString());
  const follow = editors => commands.executeCommand('setContext', 'proposal.shown', editors.some(editor => editor.document.uri.scheme === scheme));
  context.subscriptions.push(
    changes,
    workspace.registerFileSystemProvider(scheme, {
      onDidChangeFile: changes.event, watch: () => ({ dispose() {} }), readDirectory: () => [],
      stat: uri => ({ type: FileType.File, ctime: 1, mtime: 1, size: read(uri).length }),
      readFile: read,
      writeFile(uri, data) {
        texts.set(uri.path, Buffer.from(data).toString());
        log.push('write ' + uri.path.split('/').at(-1));
      },
      createDirectory() {}, delete(uri) { texts.delete(uri.path); }, rename() {},
    }),
    window.onDidChangeVisibleTextEditors(follow),
    ...['Open', 'Close', 'Save'].map(kind => workspace[`onDid${kind}TextDocument`](doc => {
      if (doc.uri.scheme === scheme) log.push(kind.toLowerCase());
    })),
    command('show', async (path, text, options) => {
      const uri = of(path);
      texts.set(uri.path, text);
      await commands.executeCommand('vscode.diff', Uri.file(path), uri, 'Proposal', options);
      return say('shown');
    }),
    command('open', async (path, options) => {
      const editor = await window.showTextDocument(of(path), { preview: false, ...options });
      say({ opened: editor.document.getText(), same: editor.document === document(of(path)) });
    }),
    command('replace', (path, text) => {
      const uri = of(path);
      texts.set(uri.path, text);
      changes.fire([{ type: 1, uri }]);
    }),
    command('edit', async (path, line, text) => {
      const edit = new WorkspaceEdit(), uri = of(path);
      edit.insert(uri, document(uri).lineAt(line).range.start, text);
      say({ applied: await workspace.applyEdit(edit), text: document(uri).lineAt(line).text });
    }),
    command('accept', async uri => {
      const doc = document(uri), edited = doc.isDirty;
      const saved = edited && await doc.save();
      await window.tabGroups.close(tabs(uri));
      say({ accepted: read(uri).toString(), edited, saved });
    }),
    command('reject', async uri => {
      await window.tabGroups.close(tabs(uri));
      say({ rejected: uri.path.split('/').at(-1) });
    }),
    command('report', path => {
      const uri = of(path), doc = document(uri), editor = window.activeTextEditor, [tab] = tabs(uri);
      say({
        text: doc?.getText(), dirty: doc?.isDirty, version: doc?.version, tab: tab && [tab.isDirty, tab.isActive],
        active: editor?.document.uri.scheme, same: editor?.document === doc, line: editor?.selection.active.line,
        visible: window.visibleTextEditors.map(editor => editor.document.uri.scheme).sort(), log: log.splice(0),
      });
    }),
  );
  return follow(window.visibleTextEditors);
};
