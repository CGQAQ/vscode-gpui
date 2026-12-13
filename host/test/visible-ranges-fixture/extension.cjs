const { commands, Range, window } = require('vscode');

const pack = ranges => ranges.map(r => [r.start.line, r.start.character, r.end.line, r.end.character]);

exports.activate = context => {
  const events = [];
  context.subscriptions.push(
    window.onDidChangeTextEditorVisibleRanges(({ textEditor, visibleRanges }) => {
      const current = textEditor.visibleRanges;
      if (!window.visibleTextEditors.includes(textEditor) || current.length !== visibleRanges.length
          || !visibleRanges.every((r, i) => r instanceof Range && r.isEqual(current[i]))) {
        window.showErrorMessage('Viewport did not match the visible TextEditor');
      }
      events.push([textEditor.viewColumn, pack(visibleRanges)]);
    }),
    commands.registerCommand('test.visibleRanges', () => {
      const views = window.visibleTextEditors.map(e => [e.viewColumn, pack(e.visibleRanges)]).sort(([a], [b]) => a - b);
      window.showInformationMessage(JSON.stringify({ views, events: events.splice(0) }));
    }),
  );
};
