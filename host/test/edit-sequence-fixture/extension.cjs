const { commands, EndOfLine, Position, Range, SnippetString, SnippetTextEdit, TextEdit, Uri, window, workspace, WorkspaceEdit } = require('vscode');

const insertion = (uri, column, text, undoStopBefore, undoStopAfter) => {
  const edit = new WorkspaceEdit();
  edit.insert(uri, new Position(0, column), text);
  return { edit, metadata: { undoStopBefore, undoStopAfter } };
};

exports.activate = context => {
  const run = async (op, path) => {
    const doc = window.activeTextEditor?.document;
    if (op === 'empty') return workspace.applyEditSequence([]);
    if (op === 'blank') return workspace.applyEditSequence([{ edit: new WorkspaceEdit() }]);
    if (op === 'closed') return workspace.applyEditSequence([
      insertion(Uri.file(path), 0, 'a'), insertion(Uri.file(path), 1, 'b'),
    ]);
    if (op === 'draft') {
      const draft = await workspace.openTextDocument({ content: 'start' });
      const ok = await workspace.applyEditSequence([
        insertion(draft.uri, 0, 'x', true, false), insertion(draft.uri, 1, 'y', false, true),
      ]);
      const text = draft.getText();
      const version = draft.version;
      const editor = await window.showTextDocument(draft);
      return { ok, text, version, shown: editor.document === draft };
    }
    const uri = doc.uri;
    const one = insertion(uri, 0, 'first');
    switch (op) {
      case 'file': {
        const edit = new WorkspaceEdit();
        edit.deleteFile(Uri.file(path));
        return workspace.applyEditSequence([one, { edit }]);
      }
      case 'mixed': return workspace.applyEditSequence([one, insertion(Uri.file(path), 0, 'second')]);
      case 'noop': return workspace.applyEditSequence([insertion(uri, 0, '')]);
      case 'invalid': return workspace.applyEditSequence([one, insertion(uri, 999, 'outside')]);
      case 'overlap': {
        const edit = new WorkspaceEdit();
        edit.delete(uri, new Range(0, 0, 0, 3));
        edit.delete(uri, new Range(0, 2, 0, 4));
        return workspace.applyEditSequence([one, { edit }]);
      }
      case 'snippet': {
        const edit = new WorkspaceEdit();
        const snippet = new SnippetString().appendPlaceholder('ok').appendTabstop(0);
        edit.set(uri, [SnippetTextEdit.insert(new Position(0, 0), snippet)]);
        return workspace.applyEditSequence([{ edit }]);
      }
      case 'eol': {
        const edit = new WorkspaceEdit();
        edit.set(uri, [TextEdit.setEndOfLine(EndOfLine.CRLF)]);
        return workspace.applyEditSequence([
          insertion(uri, 0, 'ä😀\n', true, false),
          { edit, metadata: { undoStopBefore: false, undoStopAfter: false } },
          insertion(uri, 3, '!', false, true),
        ]);
      }
      case 'seed': {
        const { edit, metadata } = insertion(uri, 0, 'hell', true, false);
        return workspace.applyEdit(edit, metadata);
      }
      case 'append': return workspace.applyEditSequence([
        insertion(uri, 4, 'o', false, false),
        insertion(uri, 5, ' world', true, false),
        insertion(uri, 11, '!'),
      ]);
      case 'smoke': {
        if (!await run('seed') || !await run('append')) return 'Sequence failed';
        return 'Sequence applied ' + doc.getText();
      }
    }
  };
  context.subscriptions.push(commands.registerCommand('test.sequence', async (...args) => {
    const result = await run(...args);
    await window.showInformationMessage(JSON.stringify(result));
  }));
};
