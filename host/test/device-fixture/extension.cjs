const vscode = require('vscode');
exports.activate = context => {
  const registration = vscode.lm.registerMcpServerDefinitionProvider('device.example', {
    provideMcpServerDefinitions: () => [new vscode.McpHttpServerDefinition(
      'Device fixture', vscode.Uri.parse('https://tools.invalid/mcp'))],
  });
  context.subscriptions.push(registration,
    vscode.commands.registerCommand('device.dispose', () => registration.dispose()),
    vscode.authentication.onDidChangeSessions(() => vscode.window.showErrorMessage('Unexpected session exposure')));
};
