const { commands, window } = require('vscode');

exports.activate = context => {
  const set = async mode => {
    await commands.executeCommand('setContext', 'conditions.mode', mode);
    window.showInformationMessage(JSON.stringify('mode ' + mode));
  };
  const plain = () => {};
  context.subscriptions.push(commands.registerCommand('conditions.mode', set),
    commands.registerCommand('conditions.plain', plain), commands.registerCommand('conditions.held', plain));
};
