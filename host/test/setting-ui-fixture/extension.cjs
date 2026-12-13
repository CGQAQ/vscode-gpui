const { commands, window, workspace, Uri } = require('vscode');

exports.activate = context => {
  const scope = { uri: Uri.joinPath(workspace.workspaceFolders[0].uri, 'src/main.rs'), languageId: 'rust' };
  function report() {
    const settings = workspace.getConfiguration('fixtureUi', scope);
    window.showInformationMessage('Fixture width ' + settings.get('width') +
      ' · ' + settings.get('colors').join(',') + ' · ' + settings.get('layout').mode + ' ' + settings.get('layout').width);
  }
  context.subscriptions.push(commands.registerCommand('fixtureUi.inspect', report), workspace.onDidChangeConfiguration(report));
};
