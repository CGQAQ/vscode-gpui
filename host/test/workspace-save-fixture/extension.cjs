const { workspace, window, commands, Uri } = require('vscode');
const report = result => window.showInformationMessage(JSON.stringify(result));

exports.activate = context => {
  context.subscriptions.push(
    commands.registerCommand('test.workspaceSaveAs', async source => {
      const uri = source.uri ? Uri.parse(source.uri) : Uri.file(source);
      const saved = await workspace.saveAs(uri);
      await report(saved instanceof Uri ? saved.fsPath : null);
    }),
    commands.registerCommand('test.workspaceSaveQueue', async source => {
      const result = await Promise.all([
        window.showInformationMessage('Choose a copy?', { modal: true }, 'Continue'),
        workspace.saveAs(Uri.file(source)), window.showInputBox({ prompt: 'Independent input' }),
      ]);
      await report(result);
    }),
    commands.registerCommand('test.workspaceSaveAll', async include => report(await workspace.saveAll(include))),
  );
};
