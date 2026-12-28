const vscode = require('vscode');

exports.activate = context => {
  const items = new vscode.EventEmitter();
  context.subscriptions.push(items,
    vscode.commands.registerCommand('guest.hello', () => vscode.window.showInformationMessage('Hello from the guest with ' +
      vscode.workspace.getConfiguration('late').get('size') + ', stored ' + context.globalState.get('visits', 0))),
    vscode.window.registerTreeDataProvider('guest.tree', { onDidChangeTreeData: items.event, getChildren: () => ['Blue Room'], getTreeItem: label => new vscode.TreeItem(label) }),
    vscode.tasks.registerTaskProvider('guest', { resolveTask: task => task, provideTasks: () => [new vscode.Task({ type: 'guest', room: 'blue' },
      vscode.TaskScope.Workspace, 'clean', 'guest', new vscode.ShellExecution('echo clean'), '$guest')] }));
  return context.globalState.update('visits', 1);
};
