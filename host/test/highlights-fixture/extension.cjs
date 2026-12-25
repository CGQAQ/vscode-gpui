const {
  commands, languages, window, Position, Range, DocumentHighlight, DocumentHighlightKind: Kind,
} = require('vscode');
const selector = { language: 'javascript', scheme: 'file', pattern: '**/highlights.js' };
const highlight = (line, start, end, kind) => new DocumentHighlight(new Range(line, start, line, end), kind);
const report = value => window.showInformationMessage(JSON.stringify(value));

exports.activate = context => {
  let pause = false;
  const primary = languages.registerDocumentHighlightProvider(selector, {
    provideDocumentHighlights(doc, position, token) {
      if (pause) {
        pause = false;
        return new Promise(resolve => {
          token.onCancellationRequested(() => {
            report('cancelled');
            resolve([]);
          });
          report('waiting');
        });
      }
      if (doc.getText().startsWith('many ')) {
        return Array.from({ length: 5050 }, (_, i) => highlight(0, i, i + 1));
      }
      if (doc.getText() === '🐈abc') {
        return [
          highlight(0, 0, 1), highlight(0, 2, 5), highlight(0, 2, 5),
          highlight(0, 2, 6), highlight(0, 3, 3), highlight(3, 0, 1),
        ];
      }
      if (position.isEqual(new Position(0, 0))) return;
      const items = [highlight(1, 16, 21, Kind.Read), highlight(0, 4, 9, Kind.Write), highlight(1, 7, 12, Kind.Write)];
      return items.some(item => item.range.contains(position)) ? items : [];
    },
  });
  context.subscriptions.push(
    primary,
    commands.registerCommand('test.nextHighlight', () => commands.executeCommand('editor.action.wordHighlight.next')),
    commands.registerCommand('test.prevHighlight', () => commands.executeCommand('editor.action.wordHighlight.prev')),
    commands.registerCommand('test.highlightsApi', async () => {
      const editor = window.activeTextEditor;
      const items = await commands.executeCommand('vscode.executeDocumentHighlights', editor.document.uri, new Position(1, 17));
      return report(items?.map(item => [
        item instanceof DocumentHighlight, item.range instanceof Range, item.kind,
        item.range.start.line, item.range.start.character, item.range.end.character,
      ]) ?? null);
    }),
    commands.registerCommand('test.waitHighlight', () => {
      pause = true;
      return report('armed');
    }),
    commands.registerCommand('test.disposeHighlight', () => primary.dispose()),
    commands.registerCommand('test.additionalHighlights', () => {
      context.subscriptions.push(languages.registerDocumentHighlightProvider(selector, {
        provideDocumentHighlights(doc, { line, character }) {
          if (line) return;
          return character === 6 ? [] : [highlight(0, 0, 3), highlight(0, 4, 9)];
        },
      }));
      return report('added');
    }),
  );
};
