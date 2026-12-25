const { commands, window } = require('vscode');

exports.activate = context => {
  const provider = { resolveCustomTextEditor(document, panel) { panel.webview.html = '<p>' + document.lineCount; } };
  context.subscriptions.push(
    window.registerCustomEditorProvider('limits.small', provider),
    window.registerCustomEditorProvider('limits.switch', provider),
    commands.registerCommand('limits.turnOn', () => commands.executeCommand('setContext', 'limits.on', true)),
  );
};
