const { commands, window, workspace } = require('vscode');

exports.activate = context => {
  const report = () => window.showInformationMessage('Theme kind ' + window.activeColorTheme.kind);
  context.subscriptions.push(
    commands.registerCommand('test.theme', report),
    window.onDidChangeActiveColorTheme(report),
    workspace.onDidChangeConfiguration(event => {
      if (event.affectsConfiguration('workbench.colorTheme')) {
        window.showInformationMessage(workspace.getConfiguration('workbench').get('colorTheme'));
      }
    }),
  );
};
