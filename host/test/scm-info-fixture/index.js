const vscode = require('vscode');

exports.activate = context => {
  const file = vscode.Uri.joinPath(vscode.workspace.workspaceFolders[0].uri, 'notes.txt');
  const observer = vscode.window.createSourceControlDiffInformation(file);
  const report = value => vscode.window.showInformationMessage(JSON.stringify(value));
  const summary = diff => diff && ({
    original: diff.original.query, version: diff.documentVersion, stale: diff.isStale,
    changes: diff.changes.map(c => [c.original.startLineNumber, c.original.endLineNumberExclusive,
      c.modified.startLineNumber, c.modified.endLineNumberExclusive]),
  });
  let previous;
  context.subscriptions.push(observer,
    observer.onDidChange(() => {
      report({ kind: 'observed', info: summary(observer.diffInformation), stale: previous?.isStale });
      previous = observer.diffInformation;
    }),
    vscode.window.onDidChangeTextEditorDiffInformation(event => {
      const info = event.textEditor.diffInformation;
      report({ kind: 'editor', column: event.textEditor.viewColumn,
        matches: info === event.diffInformation, entries: info?.map(summary) });
    }),
    vscode.commands.registerCommand('fixture.stopObserving', () => {
      observer.dispose();
      report({ kind: 'disposed' });
    }),
    vscode.commands.registerDiffInformationCommand('fixture.lineChanges', lines => report({ kind: 'lines', lines })));
};
