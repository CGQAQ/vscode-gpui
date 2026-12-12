const v = require('vscode');
const N = v.NotebookEdit;
exports.activate = context => {
  const changes = [];
  const ranges = selections => selections.map(({ start, end }) => [start, end]);
  const history = [];
  const report = data => v.window.showInformationMessage(JSON.stringify(data));
  context.subscriptions.push(
    v.window.onDidChangeNotebookEditorSelection(event => history.push(ranges(event.selections))),
    v.commands.registerCommand('test.notebookSelections', async (tag, input = []) => {
      let editor = v.window.activeNotebookEditor;
      const selections = input.map(([start, end]) => new v.NotebookRange(start, end));
      if (tag === 'show') {
        const uri = v.Uri.joinPath(v.workspace.workspaceFolders[0].uri, 'multi.gpnb');
        editor = await v.window.showNotebookDocument(await v.workspace.openNotebookDocument(uri), { selections });
      } else if (tag === 'set') {
        editor.selections = selections;
      } else if (tag === 'kernel') {
        const kernel = v.notebooks.createNotebookController('inspect-batch', 'gpui.text-notebook', 'Inspect Batch');
        kernel.supportedLanguages = ['plaintext'];
        kernel.executeHandler = cells => {
          for (const cell of cells) {
            const task = kernel.createNotebookCellExecution(cell);
            task.token.onCancellationRequested(() => task.end(false));
            task.start();
          }
          return report({ executed: cells.map(c => c.index), selections: ranges(editor.selections) });
        };
        context.subscriptions.push(kernel);
      }
      return report({ tag, ranges: ranges(editor.selections), history: history.splice(0),
        cells: editor.notebook.getCells().map(cell => cell.document.getText()) });
    }),
  );
  const visible = () => v.window.visibleNotebookEditors.map(editor => editor.viewColumn).sort((a, b) => a - b);
  const open = new Map();
  context.subscriptions.push(
    v.window.onDidChangeActiveNotebookEditor(editor => changes.push(['active', editor?.viewColumn ?? 0])),
    v.window.onDidChangeVisibleNotebookEditors(() => changes.push(['visible', visible()])),
    v.commands.registerCommand('test.notebookColumns', async (tag, file, viewColumn, preserveFocus, index) => {
      const uri = v.Uri.joinPath(v.workspace.workspaceFolders[0].uri, file);
      const book = await v.workspace.openNotebookDocument(uri);
      let editor = open.get(file);
      if (viewColumn != null) {
        const shown = await v.window.showNotebookDocument(book, { viewColumn, preserveFocus,
          selections: index == null ? undefined : [new v.NotebookRange(index, index + 1)] });
        if (editor && editor !== shown) throw new Error('Lost notebook editor identity');
        editor = shown;
        open.set(file, editor);
      } else if (tag === 'select') {
        editor.selection = new v.NotebookRange(0, 1);
        editor.revealRange(new v.NotebookRange(1, 2));
      }
      return v.window.showInformationMessage(JSON.stringify({
        tag, column: editor?.viewColumn ?? 0, selected: editor?.selection.start ?? 0,
        active: v.window.activeNotebookEditor?.viewColumn ?? 0, visible: visible(),
        group: v.window.tabGroups.activeTabGroup.viewColumn, changes: changes.splice(0),
      }));
    })
  );

  context.subscriptions.push(v.commands.registerCommand('test.notebookEdits', async mode => {
    const book = v.window.activeNotebookEditor.notebook;
    const original = book.cellAt(1);
    const before = book.version;
    const changes = [];
    const listener = v.workspace.onDidChangeNotebookDocument(event => {
      if (event.notebook === book) changes.push({ cells: event.contentChanges.length,
        metadata: event.metadata, changed: event.cellChanges.length });
    });
    const edit = new v.WorkspaceEdit();
    const inserted = new v.NotebookCellData(v.NotebookCellKind.Code, 'inserted 😀', 'plaintext');
    inserted.outputs = [new v.NotebookCellOutput([new v.NotebookCellOutputItem(Uint8Array.of(0, 255), 'image/png')])];
    const heading = new v.NotebookCellData(v.NotebookCellKind.Markup, 'new heading', 'markdown');
    const batch = [
      N.updateNotebookMetadata({ title: 'replacement' }),
      N.updateCellMetadata(1, { marker: true }),
      N.replaceCells(new v.NotebookRange(0, 1), [heading]),
      N.insertCells(1, [inserted]),
      N.deleteCells(new v.NotebookRange(2, 3)),
    ];
    if (mode === 'invalid') batch.push(N.deleteCells(new v.NotebookRange(7, 8)));
    if (mode === 'overlap') batch.push(N.deleteCells(new v.NotebookRange(0, 2)));
    if (mode === 'confirm') batch[0] = [batch[0], { needsConfirmation: true, label: 'Change metadata' }];
    if (mode === 'multi') {
      const other = v.workspace.notebookDocuments.find(other => other !== book);
      edit.set(other.uri, [N.updateNotebookMetadata({ title: 'also edited' })]);
    }
    edit.set(book.uri, batch);
    if (mode === 'mixed') edit.insert(original.document.uri, new v.Position(0, 0), 'do not apply');
    const applied = await v.workspace.applyEdit(edit);
    listener.dispose();
    await v.window.showInformationMessage(JSON.stringify({
      applied, version: book.version - before, dirty: book.isDirty,
      cells: book.getCells().map(c => c.document.getText()), original: original.index, metadata: original.metadata,
      document: book.metadata, changes,
    }));
  }));
};
