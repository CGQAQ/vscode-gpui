const { commands, languages, window, workspace, Position, Range, TextEdit } = require('vscode');
exports.activate = context => context.subscriptions.push(
  workspace.onDidChangeTextDocument(({ document, contentChanges }) => {
    if (!contentChanges.length) return;
    window.showInformationMessage(JSON.stringify(contentChanges.map(({ range: { start, end }, rangeOffset, rangeLength, text }) =>
      [start.line, start.character, end.line, end.character, rangeOffset, rangeLength, text])) + document.getText().length);
  }),
  languages.registerDocumentFormattingEditProvider('javascript', {
    provideDocumentFormattingEdits(document) {
      const text = document.getText();
      // One edit for the end of every line, or a new text.
      return text.startsWith('all')
        ? [TextEdit.replace(new Range(new Position(0, 0), document.positionAt(text.length)), 'other')]
        : Array.from({ length: document.lineCount }, (_, line) => TextEdit.insert(document.lineAt(line).range.end, ';'));
    },
  }),
  commands.registerCommand('test.tracked.ready', () => window.showInformationMessage('ready')),
  commands.registerCommand('test.tracked.edit', () => window.activeTextEditor.edit(edit => {
    edit.insert(new Position(1, 0), 'new ');
    edit.replace(new Range(0, 0, 0, 3), 'first');
  })));
