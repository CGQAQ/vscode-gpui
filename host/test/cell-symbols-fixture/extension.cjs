// Finds `class` and `def` in Python cells. A `def` with a space before it
// belongs to the class above. Its kernel only prints what it ran.
// There is a warning in cells that count.
const {
  commands, languages, notebooks, workspace, Diagnostic, DiagnosticSeverity, DocumentSymbol, NotebookCellOutput,
  NotebookCellOutputItem, Range, SymbolKind,
} = require('vscode');

const provider = {
  provideDocumentSymbols(doc) {
    const found = [];
    for (let line = 0; line < doc.lineCount; line++) {
      const { text, range } = doc.lineAt(line);
      const [, space, word, name] = text.match(/^( *)(class|def) (\w+)/) ?? [];
      if (!name) continue;
      const at = text.indexOf(name);
      const own = new Range(line, at, line, at + name.length);
      const symbol = new DocumentSymbol(name, '', word === 'class' ? SymbolKind.Class : SymbolKind.Function, range, own);
      const above = space && found.at(-1);
      if (above) {
        above.children.push(symbol);
        above.range = above.range.union(range);
      } else found.push(symbol);
    }
    return found;
  },
};
const register = () => languages.registerDocumentSymbolProvider({ language: 'python', notebookType: 'jupyter-notebook' }, provider);

const kernel = () => {
  const kernel = notebooks.createNotebookController('cell-symbols', 'jupyter-notebook', 'Cell Symbols');
  kernel.executeHandler = async cells => {
    for (const cell of cells) {
      const run = kernel.createNotebookCellExecution(cell);
      run.start();
      const text = `ran ${cell.document.lineAt(0).text}`;
      await run.replaceOutput(new NotebookCellOutput([NotebookCellOutputItem.text(text)]));
      run.end(true);
    }
  };
  return kernel;
};

const problems = () => {
  const found = languages.createDiagnosticCollection('birds');
  const look = doc => {
    if (!doc.getText().includes('count')) return;
    found.set(doc.uri, [new Diagnostic(new Range(0, 4, 0, 9), 'Birds do not count', DiagnosticSeverity.Warning)]);
  };
  workspace.textDocuments.forEach(look);
  return { dispose: workspace.onDidOpenTextDocument(look).dispose };
};

exports.activate = context => context.subscriptions.push(
  register(),
  kernel(),
  problems(),
  commands.registerCommand('test.moreSymbols', () => context.subscriptions.push(register())),
);
