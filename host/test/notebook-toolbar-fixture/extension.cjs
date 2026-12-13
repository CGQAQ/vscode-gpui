const v = require('vscode');
exports.activate = async context => {
  const register = (name, fn) => context.subscriptions.push(v.commands.registerCommand('nb.' + name, fn));
  for (const name of ['inspect', 'cell', 'output', 'status', 'wrong']) register(name, arg => {
    const uri = arg?.notebookEditor?.notebookUri;
    const editor = v.window.activeNotebookEditor;
    const valid = uri instanceof v.Uri && editor?.notebook.uri.toString() === uri.toString();
    const data = [name, arg?.source, arg?.ui, valid, editor?.selection.start];
    v.window.showInformationMessage(JSON.stringify(data));
  });
  register('hide', () => v.commands.executeCommand('setContext', 'nb.hidden', true));
  await v.commands.executeCommand('setContext', 'nb.loaded', true);
};
