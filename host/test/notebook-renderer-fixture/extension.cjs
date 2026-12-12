const vscode = require('vscode');

exports.activate = context => {
  const renderer = vscode.notebooks.createRendererMessaging('test.chart');
  context.subscriptions.push(renderer.onDidReceiveMessage(({ editor, message }) => {
    if (message === 'rendered') {
      vscode.window.showInformationMessage('Chart renderer ready');
      return;
    }
    return renderer.postMessage({ echo: message, notebook: editor.notebook.uri.fsPath }, editor);
  }));
};
