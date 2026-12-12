const vscode = require('vscode');

exports.activate = context => {
  const scripts = [
    new vscode.NotebookRendererScript(vscode.Uri.joinPath(context.extensionUri, 'kernel.mjs'), 'test.metrics'),
    new vscode.NotebookRendererScript(vscode.Uri.joinPath(context.extensionUri, '../notebook.test.mjs'), 'untrusted'),
  ];
  const kernel = vscode.notebooks.createNotebookController('metrics', 'test.metrics', 'Metrics', undefined, scripts);
  const messaging = vscode.notebooks.createRendererMessaging('test.decorator');
  context.subscriptions.push(
    kernel,
    kernel.onDidReceiveMessage(({ editor, message }) => kernel.postMessage({ metrics: message }, editor)),
    messaging.onDidReceiveMessage(({ editor, message }) => {
      if (message === 'Decorated 70%') vscode.window.showInformationMessage(message);
      else return messaging.postMessage({ decorator: message }, editor);
    }),
    vscode.workspace.registerNotebookSerializer('test.metrics', {
      deserializeNotebook(bytes) {
        const data = JSON.parse(Buffer.from(bytes).toString());
        const cell = new vscode.NotebookCellData(vscode.NotebookCellKind.Code, 'chart', 'plaintext');
        cell.outputs = data.map(mime => new vscode.NotebookCellOutput([
          vscode.NotebookCellOutputItem.json({ title: 'Metrics', value: 70 }, mime),
        ]));
        return new vscode.NotebookData([cell]);
      },
      serializeNotebook: () => Buffer.from('[]'),
    })
  );
};
