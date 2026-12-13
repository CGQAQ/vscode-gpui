const { commands, window, workspace, Uri } = require('vscode');

exports.activate = context => {
  const scope = { uri: Uri.joinPath(workspace.workspaceFolders[0].uri, 'src/main.rs'), languageId: 'rust' };
  function report() {
    const width = workspace.getConfiguration('fixtureUi', scope).get('width');
    window.showInformationMessage('Fixture width ' + width);
  }
  context.subscriptions.push(commands.registerCommand('fixtureUi.inspect', report), workspace.onDidChangeConfiguration(report));
};
