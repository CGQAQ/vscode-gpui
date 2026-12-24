// A kernel that fails at the word "bad", and a fix for it. A cell with
// "outputs" gets some that are empty.
const vscode = require('vscode');

const { NotebookCellOutput: Output, NotebookCellOutputItem: Item, Range } = vscode;

exports.activate = context => {
  const kernel = vscode.notebooks.createNotebookController('failing', 'gpui.text-notebook', 'Failing Text');
  kernel.supportedLanguages = ['plaintext'];
  kernel.executeHandler = async cells => {
    for (const cell of cells) {
      const { document } = cell;
      const task = kernel.createNotebookCellExecution(cell);
      const text = document.getText();
      task.start(Date.now());
      const at = text.indexOf('bad');
      if (at >= 0) {
        const message = 'no such word';
        if (!text.includes('silent')) await task.replaceOutput(new Output([Item.error(new Error(message))]));
        task.end(false, Date.now(), { name: 'WordError', message, stack: undefined, uri: document.uri,
          location: new Range(document.positionAt(at), document.positionAt(at + 3)) });
        continue;
      }
      const outputs = text.startsWith('outputs')
        ? [Item.text('first'), Item.text(''), Item.text('<p id=two>second</p>', 'text/html'), Item.text('', 'text/html'), Item.text('third')]
        : [Item.text(text)];
      await task.replaceOutput(outputs.map(item => new Output([item])));
      task.end(true, Date.now());
    }
  };
  // Nobody has to choose between this kernel and the one of the example.
  const prefer = book => kernel.updateNotebookAffinity(book, vscode.NotebookControllerAffinity.Preferred);
  vscode.workspace.notebookDocuments.forEach(prefer);
  const fix = {
    provideCodeActions(document, range) {
      if (document.getText(range) !== 'bad') return [];
      const action = new vscode.CodeAction('Write good', vscode.CodeActionKind.QuickFix);
      action.edit = new vscode.WorkspaceEdit();
      action.edit.replace(document.uri, range, 'good');
      return [action];
    },
  };
  context.subscriptions.push(kernel, vscode.workspace.onDidOpenNotebookDocument(prefer),
    vscode.languages.registerCodeActionsProvider({ language: 'plaintext' }, fix));
};
