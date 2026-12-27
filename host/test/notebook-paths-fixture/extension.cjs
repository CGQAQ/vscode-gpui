// Notebooks whose lines are cells, and entries in the title of their editor.
const vscode = require('vscode');
const { basename } = require('node:path');

exports.activate = context => {
  const tell = name => (uri, ...rest) => { void vscode.window.showInformationMessage(JSON.stringify([name, uri && basename(uri.path), ...rest])); };
  context.subscriptions.push(
    vscode.workspace.registerNotebookSerializer('paths.cards', {
      deserializeNotebook: bytes => new vscode.NotebookData(Buffer.from(bytes).toString().trimEnd().split('\n').map(line =>
        new vscode.NotebookCellData(vscode.NotebookCellKind.Code, line, 'plaintext'))),
      serializeNotebook: ({ cells }) => Buffer.from(cells.map(cell => cell.value + '\n').join('')),
    }),
    vscode.commands.registerCommand('paths.show', tell('show')),
    vscode.commands.registerCommand('paths.more', tell('more')),
    vscode.commands.registerCommand('paths.picture', tell('picture')),
  );
};
