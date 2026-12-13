const { window, commands, ViewColumn } = require('vscode');
const type = 'test.serialized';

function attach(panel, restored) {
  panel.webview.options = { enableScripts: true, localResourceRoots: [] };
  panel.webview.onDidReceiveMessage(message => window.showInformationMessage(JSON.stringify(message)));
  panel.webview.html = `<!DOCTYPE html><script>
    const api = acquireVsCodeApi();
    if (!${restored}) api.setState({ page: 17, label: '東京 😀' });
    api.postMessage({ restored: ${restored}, state: api.getState() });
  </script>`;
}

exports.activate = context => {
  const register = () => window.registerWebviewPanelSerializer(type, {
    async deserializeWebviewPanel(panel, state) {
      window.showInformationMessage(JSON.stringify({
        title: panel.title, active: panel.active, column: panel.viewColumn, state
      }));
      if (state?.cancel) return panel.dispose();
      attach(panel, true);
      if (state?.fail) throw new Error('Failed test serializer');
    }
  });
  let registration = register();
  let runWorker;
  context.subscriptions.push(
    { dispose: () => registration?.dispose() },
    commands.registerCommand('test.toggleSerializer', () => {
      if (registration) { registration.dispose(); registration = undefined; }
      else registration = register();
      window.showInformationMessage(JSON.stringify(!!registration));
    }),
    commands.registerCommand('test.openSerialized', () => {
      attach(window.createWebviewPanel(type, 'Saved Panel', ViewColumn.One), false);
    }),
    commands.registerCommand('test.workerPanel', () => {
      if (runWorker) return runWorker();
      runWorker = require('./worker-panel.cjs')(context, () => { runWorker = undefined; });
    })
  );
};
