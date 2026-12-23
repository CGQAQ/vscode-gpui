const vscode = require('vscode');

const seen = [];

function list(id, rows) {
  const changed = new vscode.EventEmitter();
  const view = vscode.window.createTreeView(id, {
    treeDataProvider: {
      onDidChangeTreeData: changed.event,
      getChildren: row => (row ? [] : rows),
      getTreeItem: row => new vscode.TreeItem(row),
    },
  });
  view.onDidChangeVisibility(event => seen.push([id, event.visible]));
  return { view, set(next) { rows = next; changed.fire(); } };
}

exports.activate = context => {
  const names = id => [1, 2, 3].map(at => `${id} ${at}`);
  const left = list('wide.left', names('left'));
  const right = list('wide.right', []);
  for (const id of ['wide.more', 'wide.extra', 'later.list']) list(id, names(id));
  const log = vscode.window.createOutputChannel('Wide Log');
  log.appendLine('The log of the fixture');
  let page, count = 0;
  const register = (id, run) => context.subscriptions.push(vscode.commands.registerCommand(id, run));
  register('wide.fill', () => {
    right.set(names('right'));
    left.view.badge = { value: 3, tooltip: '3 new rows' };
  });
  register('wide.count', () => {
    page.badge = { value: ++count, tooltip: `${count} on the page` };
    page.description = 'counted';
  });
  register('wide.later', () => vscode.commands.executeCommand('setContext', 'wide.later', true));
  register('wide.never', () => vscode.commands.executeCommand('setContext', 'wide.later', false));
  register('page.show', () => page.show());
  register('page.showQuietly', () => page.show(true));
  register('log.show', () => log.show());
  register('log.showQuietly', () => log.show(true));
  register('wide.report', () => vscode.window.showInformationMessage(JSON.stringify(seen.splice(0))));
  context.subscriptions.push(log, vscode.window.registerWebviewViewProvider('page.view', {
    resolveWebviewView(view) {
      page = view;
      seen.push(['page.view', 'resolved']);
      view.onDidChangeVisibility(() => seen.push(['page.view', view.visible]));
      view.webview.html = '<!doctype html><title>Page</title><p>Page is ready';
    },
  }));
};
