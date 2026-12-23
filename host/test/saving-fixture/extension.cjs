const { Diagnostic, DiagnosticSeverity, languages, Range, TextEdit, workspace } = require('vscode');

// Reports an error for each "broken" and puts spaces around equals signs.
exports.activate = context => {
  const problems = languages.createDiagnosticCollection('saving');
  const check = doc => {
    if (doc.uri.scheme !== 'file' || doc.languageId !== 'plaintext') return;
    problems.set(doc.uri, [...doc.getText().matchAll(/broken/g)].map(({ index }) =>
      new Diagnostic(new Range(doc.positionAt(index), doc.positionAt(index + 6)), 'Broken', DiagnosticSeverity.Error)));
  };
  workspace.textDocuments.forEach(check);
  context.subscriptions.push(
    problems,
    workspace.onDidOpenTextDocument(check),
    workspace.onDidChangeTextDocument(({ document }) => check(document)),
    languages.registerDocumentRangeFormattingEditProvider({ scheme: 'file', language: 'plaintext' }, {
      provideDocumentRangeFormattingEdits: (doc, range) =>
        [TextEdit.replace(range, doc.getText(range).replace(/ *= */g, ' = '))],
    }),
  );
};
