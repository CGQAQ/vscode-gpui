const v = require('vscode');
const N = v.NotebookEdit;
exports.activate = context => {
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
