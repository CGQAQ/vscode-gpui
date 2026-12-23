const { commands, languages, Position, Uri, window, workspace, WorkspaceEdit } = require('vscode');

exports.activate = context => {
  let doc;
  const events = [];
  const state = () => ({
    uri: doc.uri.toString(), text: doc.getText(), version: doc.version,
    language: doc.languageId, encoding: doc.encoding, dirty: doc.isDirty,
    draft: doc.isUntitled, closed: doc.isClosed, tracked: workspace.textDocuments.includes(doc),
    active: window.activeTextEditor?.document === doc, events: events.splice(0),
  });
  const insert = async (value, path) => {
    const edits = new WorkspaceEdit();
    edits.insert(doc.uri, new Position(0, 0), value);
    if (path) edits.insert(Uri.file(path), new Position(0, 0), value);
    return workspace.applyEdit(edits);
  };
  const act = async (op, arg, extra) => {
    switch (op) {
      case 'create':
        doc = await workspace.openTextDocument(arg);
        return state();
      case 'named':
        doc = await workspace.openTextDocument(Uri.file(arg).with({ scheme: 'untitled' }), extra);
        return state();
      case 'lookup': return doc === await workspace.openTextDocument(doc.uri);
      case 'edit': return { ok: await insert(arg, extra), ...state() };
      case 'changeMode': await languages.setTextDocumentLanguage(doc, arg); return state();
      case 'show': {
        const editor = await window.showTextDocument(doc, { preview: false });
        return { same: editor.document === doc, column: editor.viewColumn, ...state() };
      }
      case 'append': return window.activeTextEditor.edit(e => e.insert(doc.lineAt(doc.lineCount - 1).range.end, arg));
      case 'cursor':
        window.activeTextEditor.options = { cursorStyle: arg };
        return window.activeTextEditor.options.cursorStyle;
      case 'info': return state();
      case 'save': return doc.save();
      case 'saveToFile': return (await workspace.save(doc.uri))?.fsPath ?? null;
      case 'saveAs': return (await workspace.saveAs(doc.uri))?.fsPath ?? null;
      case 'saveAll': return workspace.saveAll(arg);
      case 'smoke': {
        const original = window.activeTextEditor;
        doc = await workspace.openTextDocument({ content: '😀\r\nnext', language: 'javascript', encoding: 'utf16le' });
        if (!doc.isUntitled || !doc.isDirty || window.activeTextEditor !== original || !await insert('draft ')) return 'Draft creation failed';
        const editor = await window.showTextDocument(doc);
        if (editor.document !== doc || !await editor.edit(e => e.insert(new Position(1, 4), '!'))) return 'Draft edit failed';
        return 'Draft shown';
      }
      case 'smokeSave':
        return await doc.save() ? (doc.isClosed ? 'Draft saved' : 'Draft remained open') : 'Draft cancelled';
    }
  };
  context.subscriptions.push(
    workspace.onDidOpenTextDocument(d => { if (d.isUntitled) events.push('open'); }),
    workspace.onDidCloseTextDocument(d => { if (d.isUntitled) events.push('close'); }),
    workspace.onDidChangeTextDocument(e => {
      if (e.document === doc && e.contentChanges.length) events.push(['change', e.contentChanges[0].text]);
    }),
    commands.registerCommand('test.untitled', async (...args) => {
      let result;
      try { result = await act(...args); }
      catch (error) { result = { error: String(error) }; }
      await window.showInformationMessage(JSON.stringify(result));
    }),
  );
};
