const v = require('vscode');
const range = ({ start, end }) => [start, end];
const about = editor => editor && {
  column: editor.viewColumn, selections: editor.selections.map(range), visible: editor.visibleRanges.map(range),
};
let events = [];

exports.activate = context => {
  const report = extra => v.window.showInformationMessage(JSON.stringify({
    ...extra, active: about(v.window.activeNotebookEditor), all: v.window.visibleNotebookEditors.map(about),
    same: new Set(v.window.visibleNotebookEditors.map(editor => editor.notebook)).size,
    tabs: v.window.tabGroups.all.flatMap(group => group.tabs).filter(tab => tab.input instanceof v.TabInputNotebook).length,
    text: v.window.activeTextEditor?.document.getText(), events: events.splice(0),
  }));
  const at = column => v.window.visibleNotebookEditors.find(editor => editor.viewColumn === column);
  context.subscriptions.push(
    v.window.onDidChangeVisibleNotebookEditors(editors => events.push(['visible', editors.map(editor => editor.viewColumn)])),
    v.window.onDidChangeActiveNotebookEditor(editor => events.push(['active', editor?.viewColumn])),
    v.window.onDidChangeNotebookEditorSelection(({ notebookEditor, selections }) =>
      events.push(['selections', notebookEditor.viewColumn, selections.map(range)])),
    v.commands.registerCommand('test.editors', () => report()),
    v.commands.registerCommand('test.editorsShow', async (viewColumn, start) => {
      const { notebook } = v.window.activeNotebookEditor;
      const selections = start == null ? undefined : [new v.NotebookRange(start, start + 1)];
      const editor = await v.window.showNotebookDocument(notebook, { viewColumn, selections });
      return report({ shown: about(editor) });
    }),
    v.commands.registerCommand('test.editorsSelect', (column, start) => {
      at(column).selection = new v.NotebookRange(start, start + 1);
      at(column).revealRange(new v.NotebookRange(0, 1));
      return report();
    }),
    v.commands.registerCommand('test.editorsType', async word => {
      const editor = v.window.activeTextEditor;
      const end = editor.document.lineAt(0).range.end;
      editor.selection = new v.Selection(end, end);
      return report({ typed: await editor.edit(edit => edit.insert(end, word)) });
    }),
  );
};
