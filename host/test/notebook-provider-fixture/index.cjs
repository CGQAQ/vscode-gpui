const v = require('vscode');
const type = 'gpui.text-notebook';
const uri = v.Uri.parse('shelf://birds/old/nest box.gpnb');
const message = value => v.window.showInformationMessage(JSON.stringify(value));

exports.activate = context => {
  const files = new Map(), writes = [], events = new v.EventEmitter();
  let readonly = false;
  const text = lines => new TextEncoder().encode(JSON.stringify({ cells: lines.map(line => ({ language: 'plaintext', text: line })) }));
  files.set(uri.path, text(['oak']));
  const file = at => files.get(at.path) ?? (() => { throw v.FileSystemError.FileNotFound(at); })();
  context.subscriptions.push(v.workspace.registerFileSystemProvider('shelf', {
    onDidChangeFile: events.event, watch: () => new v.Disposable(() => {}),
    stat: at => ({ type: 1, ctime: 0, mtime: writes.length, size: file(at).length, permissions: readonly ? v.FilePermission.Readonly : undefined }),
    readFile: file, writeFile(at, data) { writes.push(at.path); files.set(at.path, data); },
    readDirectory: () => [], createDirectory() {}, delete(at) { file(at); files.delete(at.path); },
    rename(from, to) { files.set(to.path, file(from)); files.delete(from.path); },
  }));
  const moved = v.Uri.parse('shelf://birds/new/twig.gpnb');
  const steps = {
    async open() { return (await v.workspace.openNotebookDocument(uri)).cellAt(0).document.getText(); },
    async show() { await v.commands.executeCommand('vscode.open', uri, { viewColumn: 1 }); },
    async with() { await v.commands.executeCommand('vscode.openWith', uri, type); },
    async cell() {
      const book = await v.workspace.openNotebookDocument(uri);
      await v.commands.executeCommand('vscode.open', book.cellAt(0).document.uri);
    },
    state() {
      const book = v.workspace.notebookDocuments.find(b => b.uri.scheme === 'shelf');
      return { uri: book?.uri.toString(), dirty: book?.isDirty, untitled: book?.isUntitled, type: book?.notebookType, writes,
        active: v.window.activeNotebookEditor?.notebook === book, tab: v.window.tabGroups.activeTabGroup.activeTab?.input?.uri?.toString() };
    },
    async insert() {
      const edit = new v.WorkspaceEdit();
      edit.set(uri, [v.NotebookEdit.insertCells(1, [new v.NotebookCellData(2, 'elm', 'plaintext')])]);
      return v.workspace.applyEdit(edit);
    },
    save: () => v.workspace.notebookDocuments[0].save(),
    saveUri: async () => (await v.workspace.save(uri))?.toString(),
    stored: () => JSON.parse(new TextDecoder().decode(files.get(uri.path))).cells.map(cell => cell.text),
    other() { files.set(uri.path, text(['ash'])); },
    lock() { readonly = true; },
    async rename() {
      const edit = new v.WorkspaceEdit();
      edit.renameFile(uri, moved);
      edit.set(moved, [v.NotebookEdit.insertCells(0, [new v.NotebookCellData(2, 'yew', 'plaintext')])]);
      return v.workspace.applyEdit(edit);
    },
    all: () => [...files].map(([path, data]) => [path, JSON.parse(new TextDecoder().decode(data)).cells.map(cell => cell.text)]),
    async remove() {
      const edit = new v.WorkspaceEdit();
      edit.deleteFile(moved);
      return v.workspace.applyEdit(edit);
    },
    unknown: () => v.workspace.openNotebookDocument(v.Uri.parse('shelf://birds/list.txt')),
    async named() {
      const book = await v.workspace.openNotebookDocument(v.Uri.parse('untitled:Twigs.gpnb'));
      return [book.uri.toString(), book.isUntitled, book.notebookType, book.cellCount];
    },
    async convert() {
      const bytes = await v.commands.executeCommand('vscode.executeNotebookToData', type, new v.NotebookData([new v.NotebookCellData(2, 'fir', 'plaintext')]));
      const book = await v.commands.executeCommand('vscode.executeDataToNotebook', type, bytes);
      return [bytes instanceof Uint8Array, book.cells.map(cell => cell.value)];
    },
  };
  context.subscriptions.push(v.commands.registerCommand('shelf.run', async step => {
    try { message(await steps[step]() ?? null); } catch (error) { message({ error: error.message }); }
  }));
};
