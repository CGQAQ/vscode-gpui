const vscode = require('vscode');
exports.activate = context => {
  const seen = [vscode.env.isMeteredConnection];
  context.subscriptions.push(
    vscode.env.onDidChangeMeteredConnection(value => seen.push([value, vscode.env.isMeteredConnection])),
    vscode.commands.registerCommand('demo.metered', () => vscode.window.showInformationMessage(JSON.stringify(seen))),
  );
};
