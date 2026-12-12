const { commands, window, workspace } = require('vscode');

exports.activate = context => {
  const report = () => window.showInformationMessage('Theme kind ' + window.activeColorTheme.kind);
  context.subscriptions.push(
    commands.registerCommand('test.theme', report),
    commands.registerCommand('test.productIcons', async () => {
      const value = workspace.getConfiguration('workbench').get('productIconTheme');
      const available = (await commands.getCommands()).includes('workbench.action.selectProductIconTheme');
      window.showInformationMessage(JSON.stringify({ value, available }));
    }),
    window.onDidChangeActiveColorTheme(report),
    workspace.onDidChangeConfiguration(event => {
      if (event.affectsConfiguration('workbench.colorTheme')) {
        window.showInformationMessage(workspace.getConfiguration('workbench').get('colorTheme'));
      }
    }),
  );
};
