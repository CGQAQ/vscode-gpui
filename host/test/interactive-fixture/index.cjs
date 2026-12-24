// The kernel of an interactive window: it adds up numbers.
const v = require('vscode');
const message = value => v.window.showInformationMessage(JSON.stringify(value));
const text = value => new v.NotebookCellOutput([v.NotebookCellOutputItem.text(value)]);

exports.activate = context => {
  const seen = [], opened = [], waiting = [];
  let order = 0;
  async function run(cells, _book, kernel) {
    for (const cell of cells) {
      const execution = kernel.createNotebookCellExecution(cell);
      execution.executionOrder = ++order;
      execution.start(1000);
      const code = cell.document.getText();
      if (code === 'wait') await new Promise(resolve => waiting.push(resolve));
      const sum = code.split('+').reduce((all, part) => all + Number(part), 0);
      const ok = code === 'wait' || Number.isFinite(sum);
      await execution.replaceOutput(ok ? [text(code === 'wait' ? 'waited' : 'sum ' + sum)]
        : [new v.NotebookCellOutput([v.NotebookCellOutputItem.error(new Error('No numbers: ' + code))])]);
      execution.end(ok, 1200);
    }
  }
  const kernels = [['adder', 'javascript'], ['other', 'json']].map(([id, language]) => {
    const kernel = v.notebooks.createNotebookController(id, 'interactive', 'Kernel ' + id, run);
    kernel.supportedLanguages = [language];
    kernel.supportsExecutionOrder = true;
    return kernel;
  });
  const book = () => v.workspace.notebookDocuments.find(book => book.notebookType === 'interactive');
  const input = () => v.workspace.textDocuments.find(doc => doc.uri.scheme === 'vscode-interactive-input');
  context.subscriptions.push(...kernels,
    v.workspace.onDidOpenTextDocument(doc => seen.push('open ' + doc.uri)),
    v.workspace.onDidCloseTextDocument(doc => seen.push('close ' + doc.uri)),
    v.workspace.onDidChangeTextDocument(({ document }) => {
      if (document.uri.scheme === 'vscode-interactive-input') seen.push('input ' + document.getText());
    }),
    v.workspace.onDidOpenNotebookDocument(book => seen.push('open ' + book.uri)),
    v.workspace.onDidCloseNotebookDocument(book => seen.push('close ' + book.uri)),
    v.workspace.onDidChangeNotebookDocument(({ contentChanges }) => {
      for (const { addedCells } of contentChanges) for (const cell of addedCells) seen.push('cell ' + cell.document.getText());
    }),
    v.languages.registerCompletionItemProvider({ scheme: 'vscode-interactive-input', language: 'javascript' }, {
      provideCompletionItems: () => ['40+2', '4000+2'].map(label => new v.CompletionItem(label, v.CompletionItemKind.Value)),
    }),
    v.commands.registerCommand('test.interactiveBar', context => message({ bar: String(context?.notebookEditor?.notebookUri) })),
    v.commands.registerCommand('test.interactiveCell', cell => message({ cell: cell?.document?.getText() ?? null })),
    v.commands.registerCommand('test.interactive', async (op, ...args) => {
      if (op === 'open' || op === 'show') {
        const [options, id, title] = args;
        const uri = op === 'show' ? opened[0].notebookUri : undefined;
        const result = await v.commands.executeCommand('interactive.open', options, uri, id && 'gpui.interactive-fixture/' + id, title);
        opened.push(result);
        return message({ notebook: result.notebookUri.toString(), input: result.inputUri.toString(),
          type: result.notebookEditor?.notebook.notebookType, column: result.notebookEditor?.viewColumn });
      }
      if (op === 'state') {
        const tab = v.window.tabGroups.activeTabGroup.activeTab;
        return message({ seen: seen.splice(0), language: input()?.languageId, text: input()?.getText(),
          dirty: book()?.isDirty, untitled: book()?.isUntitled, cells: book()?.getCells().map(cell => cell.document.getText()),
          tab: tab?.input && [tab.input.constructor.name, String(tab.input.uri), String(tab.input.inputBoxUri)],
          active: v.window.activeTextEditor?.document.uri.toString(), title: tab?.label,
          visible: v.window.visibleTextEditors.map(editor => editor.document.uri.toString()) });
      }
      if (op === 'type') {
        const edit = new v.WorkspaceEdit();
        const doc = input();
        edit.replace(doc.uri, new v.Range(new v.Position(0, 0), doc.lineAt(doc.lineCount - 1).range.end), args[0]);
        return message(await v.workspace.applyEdit(edit));
      }
      if (op === 'add') {
        const edit = new v.WorkspaceEdit();
        const cell = new v.NotebookCellData(v.NotebookCellKind.Code, args[0], 'javascript');
        edit.set(book().uri, [v.NotebookEdit.insertCells(book().cellCount, [cell])]);
        return message(await v.workspace.applyEdit(edit));
      }
      if (op === 'asks') return message({ asks: v.workspace.getConfiguration('interactiveWindow').get('promptToSaveOnClose') });
      if (op === 'release') return waiting.shift()?.();
      if (op === 'kernel') return kernels[0].dispose();
    }));
};
