const v = require('vscode');

const report = value => v.window.showInformationMessage(JSON.stringify(value));
const full = (source, language) => v.languages.computeFullSyntaxHighlighting(source, language);
const at = (doc, line, column) => v.languages.getTokenInformationAtPosition(doc, new v.Position(line, column));
function describe({ type, range }) {
  if (!(range instanceof v.Range)) throw new Error('Expected a VS Code range');
  return [type, range.start.line, range.start.character, range.end.line, range.end.character];
}

exports.activate = context => {
  const command = (name, run) => context.subscriptions.push(v.commands.registerCommand('test.syntax.' + name, run));
  context.subscriptions.push(v.workspace.registerTextDocumentContentProvider('syntax-test', {
    provideTextDocumentContent() { return '// virtual'; },
  }));
  command('smoke', async () => {
    const doc = v.window.activeTextEditor.document;
    const source = doc.getText();
    const { tokens, colorMap } = await full(source, doc.languageId);
    const length = tokens.reduce((sum, run) => sum + run.length, 0);
    const colored = tokens.some(run => run.foreground > 0 && colorMap[run.foreground]?.startsWith('#'));
    const points = [[0, 14], [1, 3], [2, 13]];
    const results = [];
    for (const [line, column] of points) results.push(await at(doc, line, column));
    const kinds = v.StandardTokenType;
    const expected = [kinds.String, kinds.Comment, kinds.RegEx];
    const valid = results.every((item, i) => item.type === expected[i] && item.range instanceof v.Range &&
      item.range.contains(new v.Position(...points[i])));
    const status = valid && length === source.length && colored
      ? 'Syntax OK ' + results.map(item => item.type).join(',')
      : 'Syntax failed ' + JSON.stringify({ length, colored, results: results.map(describe) });
    return v.window.showInformationMessage(status);
  });
  command('full', async (source, language, repeat = 1) => report(await full(source.repeat(repeat), language)));
  let retained;
  command('position', async (line, column, target) => {
    let doc = v.window.activeTextEditor?.document;
    if (target === 'virtual') doc = await v.workspace.openTextDocument(v.Uri.parse('syntax-test:/sample.syntax-sample'));
    if (target === 'cell') doc = v.workspace.notebookDocuments[0].cellAt(0).document;
    if (target === 'retain') retained = doc;
    if (target === 'closed') doc = retained;
    return report(describe(await at(doc, line, column)));
  });
  let changes = 0, listener;
  command('theme', () => {
    if (!listener) {
      listener = v.languages.onDidChangeSyntaxHighlighting(() => changes++);
      context.subscriptions.push(listener);
    }
    return report(changes);
  });
  command('gates', () => {
    const denied = (fn, proposal) => {
      try { fn(); return false; } catch (error) { return String(error).includes(proposal); }
    };
    return report([
      denied(() => full('abc', 'javascript'), 'documentSyntaxHighlighting'),
      denied(() => v.languages.onDidChangeSyntaxHighlighting, 'documentSyntaxHighlighting'),
      denied(() => at(v.window.activeTextEditor.document, 0, 0), 'tokenInformation'),
    ]);
  });
};
