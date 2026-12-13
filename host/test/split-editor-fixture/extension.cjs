const v = require('vscode');
const { window, workspace } = v;

exports.activate = context => {
  let first, beside, document, held;
  const changes = [];
  let saves = 0, closes = 0;
  const identity = editor => !editor ? null : editor === first ? 'first' : editor === beside ? 'beside' : 'other';
  const report = value => window.showInformationMessage(JSON.stringify(value));
  context.subscriptions.push(
    workspace.onDidChangeTextDocument(event => {
      if (event.document === document && event.contentChanges.length) changes.push(document.version);
    }),
    workspace.onDidSaveTextDocument(saved => { if (saved === document) saves++; }),
    workspace.onDidCloseTextDocument(closed => { if (closed === document) closes++; }),
    v.commands.registerCommand('test.editorVisibility', (op, column, target) => {
      if (column) held = window.visibleTextEditors.find(e => e.viewColumn === column);
      const result = op === 'show' ? held.show(target) : held.hide();
      return report({ synchronous: result === undefined, visible: window.visibleTextEditors.includes(held) });
    }),
    v.commands.registerCommand('test.splitEditors', async op => {
      if (op === 'split') {
        first = window.activeTextEditor;
        document = first.document;
        beside = await window.showTextDocument(document, { viewColumn: v.ViewColumn.Beside, preserveFocus: true });
      }
      if (op === 'target') {
        const range = new v.Selection(0, 5, 0, 3);
        beside.selection = range;
        beside.revealRange(range, v.TextEditorRevealType.InCenter);
        beside.options = { lineNumbers: v.TextEditorLineNumbersStyle.Off };
        const paint = window.createTextEditorDecorationType({ backgroundColor: '#fed' });
        context.subscriptions.push(paint);
        beside.setDecorations(paint, [range]);
        return report(true);
      }
      if (op === 'edit') return report(await beside.edit(builder => builder.replace(beside.selection, 'X')));
      if (op === 'save') return report(await document.save());
      const visible = window.visibleTextEditors;
      return report({
        active: identity(window.activeTextEditor),
        views: visible.map(e => [e.viewColumn, identity(e), e.selection.anchor.character, e.selection.active.character])
          .sort((a, b) => a[0] - b[0]),
        shared: visible.every(e => e.document === document),
        documents: workspace.textDocuments.filter(d => d.uri.toString() === document.uri.toString()).length,
        model: document.isClosed ? null : [document.getText(), document.version, document.isDirty],
        changes, saves, closes,
      });
    }),
  );
};
