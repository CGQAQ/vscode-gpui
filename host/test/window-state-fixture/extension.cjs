const { window, commands } = require('vscode');
exports.activate = context => {
  const report = (tag, state) => window.showInformationMessage(JSON.stringify([tag, state.focused, state.active]));
  context.subscriptions.push(window.onDidChangeWindowState(state => report('change', state)),
    commands.registerCommand('state.read', () => report('read', window.state)));
};
