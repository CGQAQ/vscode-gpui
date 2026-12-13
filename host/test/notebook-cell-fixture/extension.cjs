const v = require('vscode');
exports.activate = async context => {
  const register = (name, fn) => context.subscriptions.push(v.commands.registerCommand('cells.' + name, fn));
  for (const name of ['code', 'markup', 'outputs', 'focused', 'inactive']) register(name, cell => {
    const active = v.window.activeNotebookEditor;
    const original = cell?.notebook === active.notebook && cell === active.notebook.cellAt(cell.index);
    const data = [name, cell?.index, cell?.document?.getText(), original, active.selection.start];
    v.window.showInformationMessage(JSON.stringify(data));
  });
  register('hide', () => v.commands.executeCommand('setContext', 'cells.hidden', true));
  await v.commands.executeCommand('setContext', 'cells.loaded', true);
};
