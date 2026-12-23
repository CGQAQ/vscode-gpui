const { commands, window, Selection, TextEditorSelectionChangeKind } = require('vscode');
exports.activate = context => {
  const asList = values => values.map(s => [s.anchor.line, s.anchor.character, s.active.line, s.active.character]);
  const events = [];
  let last, count = 0;
  context.subscriptions.push(
    window.onDidChangeTextEditorSelection(event => {
      last = asList(event.selections);
      count++;
      const editor = event.textEditor;
      if (!window.visibleTextEditors.includes(editor) || JSON.stringify(asList(editor.selections)) !== JSON.stringify(last)) {
        window.showErrorMessage('Selection event did not match its visible editor');
      }
      events.push([editor.viewColumn, editor.document.version,
        event.kind === undefined ? null : TextEditorSelectionChangeKind[event.kind], last]);
    }),
    commands.registerCommand('test.selectionEvents', () => window.showInformationMessage(JSON.stringify(events.splice(0)))),
    commands.registerCommand('test.allCommands', async () =>
      window.showInformationMessage(JSON.stringify(await commands.getCommands(true)))),
    commands.registerCommand('test.cursorCommands', async (id, ...args) => {
      const respond = data => window.showInformationMessage(JSON.stringify(data));
      if (!id) return respond((await commands.getCommands(true)).filter(command => command.startsWith('cursor')));
      try {
        await commands.executeCommand(id, ...args);
        return respond({ ok: true });
      } catch (error) {
        return respond({ error: error.message });
      }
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
