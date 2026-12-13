const v = require('vscode');
exports.activate = context => {
  const events = [];
  let saveMode;
  context.subscriptions.push(v.workspace.onWillSaveTextDocument(event => {
    if (saveMode) event.waitUntil(Promise.resolve([v.TextEdit.setEndOfLine(saveMode)]));
    saveMode = undefined;
  }));
  context.subscriptions.push(
    v.workspace.onDidChangeTextDocument(e => {
      events.push([e.document.eol, e.document.version,
        e.contentChanges.map(c => [c.rangeOffset, c.rangeLength, c.text])]);
    }),
    v.commands.registerCommand('test.eol', async (op, arg, additional) => {
      const editor = v.window.activeTextEditor;
      const doc = editor.document;
      let ok = true;
      if (op === 'editor') {
        ok = await editor.edit(edit => {
          edit.setEndOfLine(arg);
          if (additional) edit.insert(doc.positionAt(doc.getText().length), additional);
        });
      } else if (op === 'insert') {
        ok = await editor.edit(edit => edit.insert(doc.positionAt(doc.getText().length), arg));
      } else if (op === 'workspace') {
        const edit = new v.WorkspaceEdit();
        edit.set(doc.uri, [v.TextEdit.setEndOfLine(arg)]);
        if (additional) edit.set(v.Uri.file(additional), [v.TextEdit.setEndOfLine(arg)]);
        ok = await v.workspace.applyEdit(edit);
      } else if (op === 'saveHook') {
        saveMode = arg;
      } else if (op === 'rename') {
        const edit = new v.WorkspaceEdit();
        const next = v.Uri.file(additional);
        edit.set(doc.uri, [v.TextEdit.setEndOfLine(arg)]);
        edit.renameFile(doc.uri, next);
        edit.insert(next, new v.Position(0, 0), 'first\n');
        ok = await v.workspace.applyEdit(edit);
      } else if (op === 'encoded') {
        const opened = await v.workspace.openTextDocument(v.Uri.file(arg), { encoding: 'windows1252' });
        if (opened.encoding !== 'windows1252' || opened.getText() !== '€' ||
            v.window.activeTextEditor !== editor || doc.encoding !== 'utf8bom') {
          throw new Error('Unexpected encoding, text or focus');
        }
        await v.commands.executeCommand('workbench.action.editor.changeEncoding');
      } else if (op === 'picker') {
        await v.commands.executeCommand('workbench.action.editor.changeEOL');
      }
      await v.window.showInformationMessage(JSON.stringify({
        ok, version: doc.version, eol: doc.eol, text: doc.getText(), dirty: doc.isDirty, events: events.splice(0),
      }));
    })
  );
};
