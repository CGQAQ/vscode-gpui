// A regular VS Code extension. The kernel transforms text without evaluating code.
const vscode = require('vscode');
const type = 'gpui.text-notebook';

const serializer = {
  deserializeNotebook(bytes) {
    const data = JSON.parse(Buffer.from(bytes).toString());
    const cells = data.cells.map(({ language, text, metadata, outputs = [], order }) => {
      const kind = language === 'markdown' ? vscode.NotebookCellKind.Markup : vscode.NotebookCellKind.Code;
      const cell = new vscode.NotebookCellData(kind, text, language);
      cell.metadata = metadata;
      if (order != null) cell.executionSummary = { executionOrder: order };
      cell.outputs = outputs.map(items => new vscode.NotebookCellOutput(items.map(({ mime, base64 }) =>
        new vscode.NotebookCellOutputItem(Buffer.from(base64, 'base64'), mime))));
      return cell;
    });
    const notebook = new vscode.NotebookData(cells);
    notebook.metadata = data.metadata;
    return notebook;
  },

  serializeNotebook(notebook) {
    const cells = notebook.cells.map(cell => ({
      language: cell.languageId, text: cell.value, metadata: cell.metadata, order: cell.executionSummary?.executionOrder,
      outputs: cell.outputs.map(output => output.items.map(({ mime, data }) =>
        ({ mime, base64: Buffer.from(data).toString('base64') }))),
    }));
    return Buffer.from(JSON.stringify({ metadata: notebook.metadata, cells }, null, 2) + '\n');
  },
};

exports.activate = context => {
  const kernel = vscode.notebooks.createNotebookController('text-uppercase', type, 'Uppercase Text');
  kernel.supportedLanguages = ['plaintext'];
  kernel.supportsExecutionOrder = true;
  let order = 0;
  kernel.executeHandler = async cells => {
    for (const cell of cells) {
      const task = kernel.createNotebookCellExecution(cell);
      task.executionOrder = ++order;
      task.start(Date.now());
      try {
        const text = cell.document.getText().toUpperCase();
        const output = new vscode.NotebookCellOutput([vscode.NotebookCellOutputItem.text(text)]);
        await task.replaceOutput(output);
        task.end(true, Date.now());
      } catch (error) {
        task.end(false, Date.now());
        throw error;
      }
    }
  };
  context.subscriptions.push(kernel, vscode.workspace.registerNotebookSerializer(type, serializer));
};
