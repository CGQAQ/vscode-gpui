// A REPL that adds up numbers. It works like the one for Python: the extension
// puts cells above the box and runs them, or the user runs what is in the box.
const v = require('vscode');
const TYPE = 'gpui.text-notebook';
const message = value => v.window.showInformationMessage(JSON.stringify(value));
const code = (text, language = 'javascript') => new v.NotebookCellData(v.NotebookCellKind.Code, text, language);

exports.activate = context => {
  const seen = [];
  let editor, order = 0;
  async function run(cells, _book, kernel) {
    for (const cell of cells) {
      const execution = kernel.createNotebookCellExecution(cell);
      execution.executionOrder = ++order;
      execution.start(1000);
      const sum = cell.document.getText().split('+').reduce((all, part) => all + Number(part), 0);
      await execution.replaceOutput([new v.NotebookCellOutput([v.NotebookCellOutputItem.text('sum ' + sum)])]);
      execution.end(true, 1200);
    }
  }
  const kernel = v.notebooks.createNotebookController('sums', TYPE, 'Sums', run);
  kernel.supportedLanguages = ['javascript'];
  kernel.supportsExecutionOrder = true;
  const book = () => v.workspace.notebookDocuments.find(book => book.notebookType === TYPE);
  context.subscriptions.push(kernel,
    v.workspace.onDidOpenNotebookDocument(book => seen.push('open ' + book.uri)),
    v.workspace.onDidCloseNotebookDocument(book => seen.push('close ' + book.uri)),
    v.commands.registerCommand('test.replBar', () => {}),
    v.commands.registerCommand('test.repl', async (op, ...args) => {
      if (op === 'open') {
        const [asRepl, texts, file] = args;
        const doc = await (file ? v.workspace.openNotebookDocument(v.Uri.file(file))
          : v.workspace.openNotebookDocument(TYPE, texts && new v.NotebookData(texts.map(text => code(text)))));
        editor = await v.window.showNotebookDocument(doc, { asRepl, viewColumn: v.ViewColumn.One });
        await v.commands.executeCommand('notebook.selectKernel', { notebookEditor: editor, id: 'sums', extension: 'gpui.repl-fixture' });
        return message({ uri: doc.uri.toString(), type: doc.notebookType, repl: editor.replOptions, cells: doc.cellCount });
      }
      // The code comes from elsewhere, such as a selection in a file.
      if (op === 'append') {
        const { notebook, replOptions: { appendIndex } } = editor;
        const edit = new v.WorkspaceEdit();
        edit.set(notebook.uri, [v.NotebookEdit.insertCells(appendIndex, [code(args[0])])]);
        const done = await v.workspace.applyEdit(edit);
        if (done) {
          const ranges = [{ start: appendIndex, end: appendIndex + 1 }];
          await v.commands.executeCommand('notebook.cell.execute', { ranges, document: notebook.uri });
        }
        return message({ done, appendIndex });
      }
      if (op === 'replace') {
        const edit = new v.WorkspaceEdit();
        const { cellCount, uri } = book();
        edit.set(uri, [v.NotebookEdit.replaceCells(new v.NotebookRange(cellCount - 1, cellCount), [code('9')])]);
        return message(await v.workspace.applyEdit(edit));
      }
      if (op === 'run') return v.commands.executeCommand('repl.execute', book().uri);
      if (op === 'state') {
        const tab = v.window.tabGroups.activeTabGroup.activeTab, shown = book();
        return message({ seen: seen.splice(0), dirty: shown?.isDirty, title: tab?.label, orders: shown?.getCells().map(cell => cell.executionSummary?.executionOrder ?? null),
          cells: shown?.getCells().map(cell => [cell.document.languageId, cell.document.getText()]),
          tab: tab?.input && [tab.input.constructor.name, tab.input.notebookType, String(tab.input.uri)],
          active: v.window.activeTextEditor?.document.uri.toString(), editor: v.window.activeNotebookEditor?.replOptions,
          visible: v.window.visibleTextEditors.map(({ document }) => document.getText()) });
      }
    }));
};
