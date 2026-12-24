// A kernel that fails, or waits for a command, if the text of a cell says so.
const vscode = require('vscode');

exports.activate = context => {
  const kernel = vscode.notebooks.createNotebookController('slow-text', 'gpui.text-notebook', 'Slow Text');
  kernel.supportedLanguages = ['plaintext'];
  let finish;
  kernel.executeHandler = async cells => {
    for (const cell of cells) {
      const task = kernel.createNotebookCellExecution(cell);
      const text = cell.document.getText();
      task.start(Date.now());
      if (text === 'wait') await new Promise(resolve => { finish = resolve; });
      task.end(text !== 'fail', Date.now());
    }
  };
  context.subscriptions.push(kernel, vscode.commands.registerCommand('look.finish', () => finish?.()));
};
