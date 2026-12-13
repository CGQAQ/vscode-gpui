const v = require('vscode');
const type = 'gpui.text-notebook';
const code = text => new v.NotebookCellData(v.NotebookCellKind.Code, text, 'plaintext');
const message = value => v.window.showInformationMessage(JSON.stringify(value));

exports.activate = context => {
  const books = [], saved = [], closed = [], changes = [];
  context.subscriptions.push(
    v.workspace.onDidChangeNotebookDocument(e => changes.push({ uri: e.notebook.uri.toString(), dirty: e.notebook.isDirty,
      added: e.contentChanges.flatMap(change => change.addedCells.map(cell => cell.document.getText())) })),
    v.workspace.onDidSaveNotebookDocument(book => saved.push(book.uri.toString())),
    v.workspace.onDidCloseNotebookDocument(book => closed.push(book.uri.toString())),
    v.commands.registerCommand('test.createNotebook', async (op = 'populate', index = 0) => {
      let book = books[index];
      if (['create', 'empty', 'populate', 'hidden'].includes(op)) {
        const cell = code('hello');
        cell.metadata = { label: 'cell metadata' };
        cell.outputs = [new v.NotebookCellOutput([v.NotebookCellOutputItem.text('hello result'),
          new v.NotebookCellOutputItem(new Uint8Array([0, 1, 255]), 'application/octet-stream')])];
        const data = new v.NotebookData(op === 'empty' ? [] : [cell]);
        data.metadata = { label: 'notebook metadata' };
        book = await v.workspace.openNotebookDocument(type, op === 'create' ? undefined : data);
        books.push(book);
        if (op === 'populate') await v.window.showNotebookDocument(book);
      } else if (op === 'show') {
        await v.window.showNotebookDocument(book);
      } else if (op === 'insert') {
        const edit = new v.WorkspaceEdit();
        edit.set(book.uri, [v.NotebookEdit.insertCells(0, [code('inserted')])]);
        if (!await v.workspace.applyEdit(edit)) throw new Error('Cannot insert into draft');
      } else if (op === 'save') {
        return message(await book.save());
      } else if (op === 'workspaceSave' || op === 'workspaceSaveAs') {
        const result = op === 'workspaceSave' ? await v.workspace.save(book.uri) : await v.workspace.saveAs(book.uri);
        return message(result?.fsPath ?? false);
      } else if (op === 'saveAll' || op === 'skipUntitled') {
        return message(await v.workspace.saveAll(op === 'saveAll'));
      } else if (op === 'closeInfo') {
        return message({ closed, saved, isClosed: book.isClosed, loaded: v.workspace.notebookDocuments.map(b => b.uri.toString()) });
      } else if (op === 'badType') {
        try { await v.workspace.openNotebookDocument('missing.type'); } catch (error) { return message(error.message); }
        return message('Unexpected success');
      } else if (op === 'stale') {
        try { await v.workspace.openNotebookDocument(book.uri); } catch (error) { return message(error.message); }
        return message('Unexpected success');
      }
      const current = v.window.activeNotebookEditor?.notebook;
      const tab = v.window.tabGroups.activeTabGroup.activeTab?.input;
      const cell = book.cellCount ? book.cellAt(0) : undefined;
      message({ changes, same: await v.workspace.openNotebookDocument(book.uri) === book, uri: book.uri.toString(),
        active: current === book, tab: tab instanceof v.TabInputNotebook && tab.uri.toString(),
        dirty: book.isDirty, untitled: book.isUntitled, count: book.cellCount, metadata: book.metadata,
        text: cell?.document.getText(), cellUri: cell?.document.uri.toString(), cellMetadata: cell?.metadata,
        bytes: cell?.outputs[0]?.items[1] && Array.from(cell.outputs[0].items[1].data) });
    }),
  );
};
