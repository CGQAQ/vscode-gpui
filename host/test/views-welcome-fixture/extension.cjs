const vscode = require('vscode');

exports.activate = context => {
  const tasks = [];
  const changed = new vscode.EventEmitter();
  const tree = rows => ({
    onDidChangeTreeData: changed.event,
    getChildren: row => (row ? [] : rows),
    getTreeItem: row => new vscode.TreeItem(row),
  });
  const register = (id, run) => context.subscriptions.push(vscode.commands.registerCommand(id, run));
  vscode.window.createTreeView('welcome.tasks', { treeDataProvider: tree(tasks) });
  register('welcome.add', (count = 1) => {
    for (let at = 0; at < count; at++) tasks.push('Task ' + (tasks.length + 1));
    changed.fire();
  });
  register('welcome.clear', () => {
    tasks.length = 0;
    changed.fire();
  });
  // The view stays without a provider until then.
  register('welcome.signIn', async () => {
    await vscode.commands.executeCommand('setContext', 'welcome.signedIn', true);
    vscode.window.createTreeView('welcome.account', { treeDataProvider: tree(['Someone']) });
  });
};
