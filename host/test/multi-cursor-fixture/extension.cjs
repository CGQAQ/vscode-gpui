const { commands, window, Selection } = require('vscode');
exports.activate = context => {
  const asList = values => values.map(s => [s.anchor.line, s.anchor.character, s.active.line, s.active.character]);
  let last, count = 0;
  context.subscriptions.push(
    window.onDidChangeTextEditorSelection(event => {
      last = asList(event.selections);
      count++;
    }),
    commands.registerCommand('test.selectCursors', () => {
      window.activeTextEditor.selections = [
        new Selection(1, 3, 1, 0), new Selection(0, 0, 0, 3), new Selection(0, 6, 0, 4),
      ];
    }),
    commands.registerCommand('test.inspectCursors', async (command, ...args) => {
      if (command) await commands.executeCommand(command, ...args);
      const editor = window.activeTextEditor;
      await window.showInformationMessage(JSON.stringify({
        cursors: asList(editor.selections), count, last,
        selected: editor.selections.map(s => editor.document.getText(s)),
      }));
    }),
  );
};
