const vscode = require('vscode');

const lists = {
  'places.log': ['Nothing happened'], 'places.moon': ['Io', 'Europa'], 'places.moon.files': ['crater.txt'], 'places.moon.ports': ['8080'],
  'places.jar': ['Jam'], 'places.jar.files': ['label.txt'], 'places.late': ['Pluto'],
};

exports.activate = context => {
  for (const [id, rows] of Object.entries(lists)) {
    context.subscriptions.push(vscode.window.registerTreeDataProvider(id, {
      getChildren: row => row ? [] : rows, getTreeItem: row => new vscode.TreeItem(row),
    }));
  }
  context.subscriptions.push(
    vscode.commands.registerCommand('places.issues', () => 'https://places.test/issues'),
    vscode.commands.registerCommand('places.add', () => vscode.window.showInformationMessage('A new place')),
    vscode.commands.registerCommand('places.lateNow', () => vscode.commands.executeCommand('setContext', 'places.late', true)),
  );
};
