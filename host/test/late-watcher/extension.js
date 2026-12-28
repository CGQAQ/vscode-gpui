const vscode = require('vscode');

// Runs before the other extension comes, and says what it sees of it.
exports.activate = context => {
  const started = Date.now(), seen = [];
  const setting = () => vscode.workspace.getConfiguration('late').get('size');
  const tabs = () => vscode.workspace.getConfiguration('editor', { languageId: 'late' }).get('tabSize');
  context.subscriptions.push(
    vscode.extensions.onDidChange(() => seen.push('extensions ' + vscode.extensions.all.filter(({ id }) => id === 'late.guest').length)),
    vscode.workspace.onDidChangeConfiguration(event => { if (event.affectsConfiguration('late.size')) seen.push('setting ' + setting()); }),
    vscode.commands.registerCommand('watcher.report', async () => vscode.window.showInformationMessage(JSON.stringify({
      started, seen, size: setting() ?? null, tabs: tabs(), languages: (await vscode.languages.getLanguages()).includes('late'),
      active: vscode.extensions.getExtension('late.guest')?.isActive,
      commands: (await vscode.commands.getCommands()).filter(id => id.startsWith('guest.')),
    }))),
  );
};
