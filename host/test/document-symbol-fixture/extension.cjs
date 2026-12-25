const { commands, languages, window, Range, SymbolKind, SymbolInformation, DocumentSymbol } = require('vscode');

const selector = { scheme: 'file', language: 'javascript', pattern: '**/symbols.js' };
const report = value => window.showInformationMessage(JSON.stringify(value));
const span = r => [r.start.line, r.start.character, r.end.line, r.end.character];
const describe = s => ({
  name: s.name, info: s instanceof SymbolInformation, file: s.location.uri.fsPath,
  range: span(s.location.range), selection: span(s.selectionRange), children: s.children.map(describe),
});

function hierarchy(doc) {
  if (doc.getText() === 'many') {
    const range = new Range(0, 0, 0, 4);
    return Array.from({ length: 2050 }, (_, i) =>
      new DocumentSymbol(i ? String(i) : 'a'.repeat(300), '', SymbolKind.Field, range, range));
  }
  if (doc.getText() === 'nested\n🐈abc') {
    const root = new DocumentSymbol('root', '', SymbolKind.Module, new Range(0, 0, 1, 5), new Range(0, 0, 0, 6));
    const body = new Range(1, 0, 1, 5);
    const parent = new DocumentSymbol('parent', '', SymbolKind.Class, body, new Range(1, 2, 1, 3));
    root.children = [parent];
    parent.children = [
      new DocumentSymbol('end', '', SymbolKind.Field, new Range(1, 4, 1, 5), new Range(1, 4, 1, 5)),
      new DocumentSymbol('split', '', SymbolKind.Field, body, new Range(1, 1, 1, 2)),
      new DocumentSymbol('start', '', SymbolKind.Field, new Range(1, 3, 1, 4), new Range(1, 3, 1, 4)),
    ];
    return [root];
  }
  const animal = new DocumentSymbol('Animal', 'class Animal', SymbolKind.Class, new Range(0, 0, 2, 1), new Range(0, 6, 0, 12));
  animal.children = [
    new DocumentSymbol('speak', 'speak()', SymbolKind.Method, new Range(1, 2, 1, 19), new Range(1, 9, 1, 14)),
  ];
  return [animal];
}

exports.activate = context => {
  let pause = false;
  const legacy = languages.registerDocumentSymbolProvider(selector, {
    provideDocumentSymbols(doc) {
      if (doc.getText().startsWith('class Animal')) {
        return [new SymbolInformation('answer', SymbolKind.Variable, new Range(3, 6, 3, 12), doc.uri)];
      }
    },
  }, { label: 'Old answers' });
  const tree = languages.registerDocumentSymbolProvider(selector, {
    provideDocumentSymbols(doc, token) {
      if (!pause) return hierarchy(doc);
      pause = false;
      return new Promise(resolve => {
        token.onCancellationRequested(() => {
          report('cancelled');
          resolve([]);
        });
        report('waiting');
      });
    },
  });
  context.subscriptions.push(
    legacy, tree,
    commands.registerCommand('test.gotoSymbol', () => commands.executeCommand('workbench.action.gotoSymbol')),
    commands.registerCommand('test.symbolApi', async () => {
      const uri = window.activeTextEditor.document.uri;
      const symbols = await commands.executeCommand('vscode.executeDocumentSymbolProvider', uri);
      return report(symbols?.map(describe) ?? null);
    }),
    commands.registerCommand('test.pauseSymbols', () => {
      pause = true;
      return report('armed');
    }),
    commands.registerCommand('test.removeSymbols', () => tree.dispose()),
  );
};
