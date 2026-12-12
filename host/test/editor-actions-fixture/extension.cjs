const { commands, Uri, window } = require('vscode');
const { basename } = require('node:path');

exports.activate = context => {
  const register = (name, fn) => context.subscriptions.push(commands.registerCommand('actions.' + name, fn));
  for (const name of ['inspect', 'selection', 'dirty', 'plain', 'other', 'art']) {
    register(name, (uri, group) => window.showInformationMessage(JSON.stringify([
      name, Uri.isUri(uri) ? basename(uri.fsPath) : null, group?.groupId,
    ])));
  }
  register('enable', () => commands.executeCommand('setContext', 'actions.enabled', true));
  register('hide', () => commands.executeCommand('setContext', 'actions.locked', true));
};
