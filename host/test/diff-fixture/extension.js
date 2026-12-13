const { commands, window, workspace, Uri, FileType, EventEmitter, TabInputTextDiff, Range, ViewColumn, WorkspaceEdit } = require('vscode');

exports.activate = async context => {
  const files = new EventEmitter();
  const after = Buffer.from('line one\nnew text\n');
  const command = commands.registerCommand;
  const action = verb => resource => window.showInformationMessage(verb + ' ' + resource.toString());
  const pack = ranges => ranges.map(r => [r.start.line, r.start.character, r.end.line, r.end.character]);
  const editors = new WeakMap();
  const events = [];
  let next = 1;
  function identity(editor) {
    if (!editors.has(editor)) editors.set(editor, next++);
    return editors.get(editor);
  }
  context.subscriptions.push(
    files,
    workspace.registerTextDocumentContentProvider('_test_left', {
      provideTextDocumentContent: () => 'line one\nold text\n',
    }),
    workspace.registerFileSystemProvider('_test_right', {
      onDidChangeFile: files.event, watch() {}, readDirectory: () => [],
      stat: () => ({ type: FileType.File, ctime: 0, mtime: 0, size: after.length }),
      readFile: uri => uri.path === '/binary' ? Buffer.from([255]) : after,
      writeFile() {}, createDirectory() {}, delete() {}, rename() {},
    }, { isReadonly: true }),
    command('test.diff', (left, right, preserveFocus = false, viewColumn) => commands.executeCommand('vscode.diff',
      Uri.parse(left || '_test_left:/sample.js'), Uri.parse(right || '_test_right:/sample.js'),
      'Review Changes', { preserveFocus, viewColumn })),
    command('test.acceptDiff', action('Accepted')),
    command('test.rejectDiff', action('Rejected')),
    window.onDidChangeTextEditorVisibleRanges(({ textEditor, visibleRanges }) => {
      events.push([identity(textEditor), pack(visibleRanges)]);
    }),
    command('test.diffViews', async (column, op, kind) => {
      const visible = window.visibleTextEditors.slice().sort((a, b) => a.viewColumn - b.viewColumn);
      const target = visible.find(e => e.viewColumn === column);
      let edited;
      if (op === 'edit') edited = await target.edit(builder => builder.replace(new Range(0, 0, 0, 1), 'changed'));
      if (Array.isArray(op)) target.revealRange(new Range(...op), kind);
      return window.showInformationMessage(JSON.stringify({
        active: window.activeTextEditor?.viewColumn, edited, events: events.splice(0),
        views: visible.map(e => [identity(e), pack(e.visibleRanges)]),
      }));
    }),
    command('test.localDiff', async op => {
      const report = value => window.showInformationMessage(JSON.stringify(value));
      let editor = window.activeTextEditor;
      if (op === 'metadata') return report([editor.document.languageId, editor.document.encoding]);
      if (op === 'write') {
        const doc = editor.document;
        const span = new Range(0, 0, 0, 1);
        const batch = new WorkspaceEdit();
        batch.replace(doc.uri, span, 'changed');
        return report({
          cached: await workspace.openTextDocument(doc.uri) === doc,
          edited: await editor.edit(builder => builder.replace(span, 'changed')),
          saved: await doc.save(), workspaceSaved: !!(await workspace.save(doc.uri)),
          savedAs: !!(await workspace.saveAs(doc.uri)),
          applied: await workspace.applyEdit(batch),
        });
      }
      let reused;
      if (op === 'show') {
        const cached = await workspace.openTextDocument(editor.document.uri);
        editor = await window.showTextDocument(cached, { viewColumn: ViewColumn.Beside, preview: false });
        reused = editor.document === cached;
      }
      const doc = editor.document;
      return report({
        uri: doc.uri.toString(), text: doc.getText(), version: doc.version, dirty: doc.isDirty, readonly: doc.isReadonly,
        column: editor.viewColumn, documents: workspace.textDocuments.length, reused,
        shared: window.visibleTextEditors.filter(e => e.document === doc).map(e => e.viewColumn).sort(),
      });
    }),
    command('test.inspectDiff', () => {
      const doc = window.activeTextEditor?.document;
      const input = window.tabGroups.activeTabGroup.activeTab?.input;
      return window.showInformationMessage(JSON.stringify({
        uri: doc?.uri.toString(), text: doc?.getText(),
        diff: input instanceof TabInputTextDiff && [input.original.toString(), input.modified.toString()],
        documents: workspace.textDocuments.map(document => document.uri.toString()),
      }));
    }),
  );
  await commands.executeCommand('setContext', 'test.reviewingDiff', true);
};
