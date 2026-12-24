// Runs what a test sends, with the API of the Git extension.
const { renameSync, writeFileSync } = require('node:fs');
const vscode = require('vscode');

exports.activate = async context => {
  const git = await vscode.extensions.getExtension('vscode.git').activate();
  const scope = { vscode, git, api: git.getAPI(1), uri: path => vscode.Uri.file(path), kept: {} };
  context.subscriptions.push(vscode.commands.registerCommand('fixture.git.run', async (source, args, file) => {
    let value;
    try {
      value = await (0, eval)(`(${source})`)({ ...scope, args });
    } catch (error) {
      value = { failed: error.message, code: error.gitErrorCode };
    }
    const text = JSON.stringify(value ?? null);
    if (!file) return void vscode.window.showInformationMessage(text);
    // Nobody reads half of it.
    writeFileSync(file + '.new', text);
    renameSync(file + '.new', file);
  }));
};
