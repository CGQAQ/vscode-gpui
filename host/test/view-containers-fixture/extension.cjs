const vscode = require('vscode');

const seen = [];

function list(id, count, options) {
  const rows = Array.from({ length: count }, (_, at) => `${id} ${at + 1}`);
  const view = vscode.window.createTreeView(id, {
    ...options,
    treeDataProvider: { getChildren: row => (row ? [] : rows), getTreeItem: row => new vscode.TreeItem(row) },
  });
  view.onDidChangeVisibility(event => seen.push([id, event.visible]));
  return view;
}

exports.activate = context => {
  const files = list('box.files', 30);
  for (const id of ['box.extra', 'single.list', 'aside.first', 'aside.second', 'below.list', 'box.inside']) list(id, 3);
  const register = (id, run) => context.subscriptions.push(vscode.commands.registerCommand(id, run));
  register('box.touch', () => vscode.window.showInformationMessage('Touched'));
  register('box.register', () => void list('box.late', 2));
  register('box.label', () => {
    files.description = 'on disk';
    files.badge = { value: 4, tooltip: '4 changed files' };
  });
  register('box.report', () => vscode.window.showInformationMessage(JSON.stringify(seen.splice(0))));
  context.subscriptions.push(vscode.window.registerWebviewViewProvider('box.page', {
    resolveWebviewView(view) {
      seen.push(['box.page', 'resolved']);
      view.webview.html = '<!doctype html><title>Page</title><p>Page is ready';
    },
  }));
};
