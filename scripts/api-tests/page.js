// Runs tests in a page of the app, for code that is made for one.
const fs = require('node:fs'), path = require('node:path'), vscode = require('vscode');

exports.start = options => {
  const results = path.join(__dirname, '../results.jsonl');
  // Let the window settle first.
  setTimeout(() => {
    const { webview } = vscode.window.createWebviewPanel('tests', 'Tests', vscode.ViewColumn.One, { enableScripts: true });
    webview.onDidReceiveMessage(row => fs.appendFileSync(results, JSON.stringify(row) + '\n'));
    const script = webview.asWebviewUri(vscode.Uri.file(path.join(__dirname, 'page.js')));
    // A page that does not load tells it, too.
    const start = `const api = acquireVsCodeApi(), options = ${JSON.stringify(options)};
      acquireVsCodeApi = () => api;
      onerror = message => {
        api.postMessage({ test: 'the page', result: 'fail', error: String(message) });
        api.postMessage({ end: true });
      };`;
    webview.html = `<!DOCTYPE html><body><script>${start}</script><script src="${script}" onerror="window.onerror('There is no script.')"></script>`;
  }, 4000);
};
