const vscode = require('vscode');

const seen = [];

function list(id, count) {
  const rows = Array.from({ length: count }, (_, at) => `${id.slice(6)} ${at + 1}`);
  const view = vscode.window.createTreeView(id, {
    treeDataProvider: { getChildren: row => (row ? [] : rows), getTreeItem: row => new vscode.TreeItem(row) },
  });
  view.onDidChangeVisibility(event => seen.push([id, event.visible]));
  return view;
}

exports.activate = context => {
  const scripts = list('guest.scripts', 30);
  for (const id of ['extra', 'branches', 'points', 'results', 'closed', 'lost']) list('guest.' + id, 3);
  const register = (id, run) => context.subscriptions.push(vscode.commands.registerCommand(id, run));
  register('guest.touch', () => vscode.window.showInformationMessage('Touched'));
  register('guest.label', () => {
    scripts.description = 'npm';
    scripts.badge = { value: 5, tooltip: '5 scripts' };
  });
  register('guest.report', () => vscode.window.showInformationMessage(JSON.stringify(seen.splice(0))));
  context.subscriptions.push(vscode.window.registerWebviewViewProvider('guest.page', {
    resolveWebviewView(view) {
      view.webview.html = '<!doctype html><title>Page</title><p>Page is ready';
    },
  }));
};
