const { languages, SemanticTokensBuilder, SemanticTokensLegend } = require('vscode');

const legend = new SemanticTokensLegend(['bird', 'egg', 'number', 'comment', 'label', 'unknown'], ['rare', 'static']);

// Each line names a type and its modifiers.
exports.activate = context => context.subscriptions.push(languages.registerDocumentSemanticTokensProvider({ scheme: 'file' }, {
  provideDocumentSemanticTokens(doc) {
    const builder = new SemanticTokensBuilder(legend);
    for (let i = 0; i < doc.lineCount; i++) {
      const { text, range } = doc.lineAt(i), [type, ...modifiers] = text.split('.');
      if (text) builder.push(range, type, modifiers);
    }
    return builder.build();
  },
}, legend));
