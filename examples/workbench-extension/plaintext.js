const { CompletionItem, CompletionItemKind, Range, TextEdit, languages } = require('vscode');

exports.register = context => {
  context.subscriptions.push(
    languages.registerDocumentFormattingEditProvider('plaintext', {
      provideDocumentFormattingEdits(doc) {
        const text = doc.getText();
        // Trim trailing spaces and tabs while preserving indentation and line endings.
        const clean = text.replace(/[ \t]+$/gm, '');
        if (clean === text) return [];
        const range = new Range(doc.positionAt(0), doc.positionAt(text.length));
        return [TextEdit.replace(range, clean)];
      },
    }),
    languages.registerCompletionItemProvider('plaintext', {
      provideCompletionItems(doc, position) {
        const range = doc.getWordRangeAtPosition(position);
        const prefix = range ? doc.getText(new Range(range.start, position)).toLowerCase() : '';
        return ['TODO', 'NOTE', 'FIXME'].filter(label => label.toLowerCase().startsWith(prefix))
          .map(label => {
            const item = new CompletionItem(label, CompletionItemKind.Text);
            item.insertText = label + ': ';
            item.detail = 'Insert a plain text annotation';
            item.range = range;
            return item;
          });
      },
    }),
  );
};
