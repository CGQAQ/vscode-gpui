const vscode = require('vscode');

exports.activate = context => {
  context.subscriptions.push(vscode.commands.registerCommand('web.calls', () => vscode.commands.executeCommand('guest.hello')));
};
