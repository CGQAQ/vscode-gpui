// Notebooks of several types, and an editor with a page. Some files have more than one of them.
const vscode = require('vscode');

/** Each line is a cell, with the type of the notebook in front. */
const lines = type => ({
  deserializeNotebook: bytes => new vscode.NotebookData(Buffer.from(bytes).toString().trimEnd().split('\n').map(line =>
    new vscode.NotebookCellData(vscode.NotebookCellKind.Code, type + ' ' + line, 'plaintext'))),
  serializeNotebook: ({ cells }) => Buffer.from(cells.map(cell => cell.value.replace(/^\w+ /, '') + '\n').join('')),
});

/** Each byte is a cell. */
const bytes = {
  deserializeNotebook: data => new vscode.NotebookData([...data].map(byte =>
    new vscode.NotebookCellData(vscode.NotebookCellKind.Code, String(byte), 'plaintext'))),
  serializeNotebook: ({ cells }) => Buffer.from(cells.map(cell => +cell.value)),
};

exports.activate = context => {
  context.subscriptions.push(
    vscode.workspace.registerNotebookSerializer('kinds.table', lines('table')),
    vscode.workspace.registerNotebookSerializer('kinds.list', lines('list')),
    vscode.workspace.registerNotebookSerializer('kinds.bytes', bytes),
    vscode.window.registerCustomEditorProvider('kinds.card', {
      resolveCustomTextEditor(document, panel) { panel.webview.html = '<h1>' + document.getText() + '</h1>'; },
    }),
  );
};
