// Formatters and code actions for the cells of a notebook.
const { commands, languages, window, workspace, CodeAction, CodeActionKind, Range, TextEdit, WorkspaceEdit } = require('vscode');

const report = value => window.showInformationMessage(JSON.stringify(value));
const whole = doc => new Range(0, 0, doc.lineCount, 0);
const notebook = { notebookType: 'jupyter-notebook' };
const cellsOf = doc => workspace.notebookDocuments.find(book => book.getCells().some(cell => cell.document === doc)).getCells();

/** Spaces around `=`, and `>` at the start of a line is one step. */
const spaced = {
  provideDocumentFormattingEdits(doc, { insertSpaces, tabSize }) {
    const step = insertSpaces ? ' '.repeat(tabSize) : '\t';
    const text = doc.getText().replace(/ *= */g, ' = ').replace(/^>/gm, step);
    return text === doc.getText() ? [] : [TextEdit.replace(whole(doc), text)];
  },
};
const marked = mark => ({
  provideDocumentFormattingEdits: doc => doc.getText().startsWith(mark) ? [] : [TextEdit.insert(doc.positionAt(0), mark)],
});

/** An action that replaces a word in some cells. */
const action = (kind, from, to, targets) => ({
  provideCodeActions(doc) {
    const edit = new WorkspaceEdit();
    let found = false;
    for (const { document } of targets(cellsOf(doc), doc)) {
      const at = document.getText().indexOf(from);
      if (at < 0) continue;
      found = true;
      edit.replace(document.uri, new Range(document.positionAt(at), document.positionAt(at + from.length)), to);
    }
    if (!found) return [];
    const result = new CodeAction(kind.value, kind);
    result.edit = edit;
    return [result];
  },
});
const register = (kind, ...rest) => {
  const value = CodeActionKind.Empty.append(kind);
  return languages.registerCodeActionsProvider({ ...notebook, language: 'python' }, action(value, ...rest), { providedCodeActionKinds: [value] });
};
const own = (cells, doc) => cells.filter(cell => cell.document === doc);
const all = cells => cells;

exports.activate = context => context.subscriptions.push(
  languages.registerDocumentFormattingEditProvider({ ...notebook, language: 'python' }, spaced),
  languages.registerDocumentFormattingEditProvider({ ...notebook, language: 'julia' }, marked('# first\n')),
  languages.registerDocumentFormattingEditProvider({ ...notebook, language: 'julia' }, marked('# second\n')),
  register('source.fixAll.words', 'bad', 'good', own),
  register('source.everywhere', 'here', 'there', all),
  register('notebook.source.words', 'old', 'new', all),
  commands.registerCommand('test.wholeFormatter', () => {
    context.subscriptions.push(register('notebook.format', 'loud', 'LOUD', all));
    return report('ready');
  }),
);
