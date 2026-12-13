const v = require('vscode');

// Both module initialization and command execution should see the same bundle.
const welcome = v.l10n.t('Welcome, {0}!', 'Ada');
exports.activate = context => {
  context.subscriptions.push(v.commands.registerCommand(context.extension.id + '.inspect', () =>
    v.window.showInformationMessage(JSON.stringify({
      language: v.env.language, welcome,
      uri: v.l10n.uri?.toString() ?? null,
      bundle: v.l10n.bundle ?? null,
      named: v.l10n.t('Open {file}', { file: 'café.txt' }),
      noted: v.l10n.t({ message: 'Save', comment: ['file', 'verb'] }),
      missing: v.l10n.t('Missing {0}', 42),
    }))));
};
