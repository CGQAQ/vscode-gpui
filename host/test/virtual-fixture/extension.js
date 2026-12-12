const { commands, window, workspace, Uri, EventEmitter, Range, Selection, ViewColumn, TabInputText } = require('vscode');

exports.activate = context => {
  const update = new EventEmitter();
  const primary = Uri.parse('snapshot://project/notes.txt?ref=main#v1');
  let content = 'Published 😀\nOriginal text';
  const log = data => window.showInformationMessage(JSON.stringify(data));
  const command = commands.registerCommand;
  context.subscriptions.push(
    update,
    workspace.registerTextDocumentContentProvider('snapshot', {
      onDidChange: update.event,
      provideTextDocumentContent: () => content,
    }),
    command('test.virtual', async () => {
      const editor = await window.showTextDocument(primary, {
        preview: true, viewColumn: ViewColumn.Beside, selection: new Range(0, 10, 0, 12),
      });
      const doc = editor.document;
      const tab = window.tabGroups.activeTabGroup.activeTab;
      await log({ shown: doc.uri.toString(), column: editor.viewColumn, selected: doc.getText(editor.selection),
        input: tab.input instanceof TabInputText && tab.input.uri.toString(), preview: tab.isPreview });
    }),
    command('test.inspectSnapshot', resource => {
      const editor = window.activeTextEditor;
      return log({ resource: resource?.toString(), active: editor?.document.uri.toString(),
        selected: editor?.document.getText(editor.selection), text: editor?.document.getText(),
        documents: workspace.textDocuments.map(doc => doc.uri.toString()) });
    }),
    command('test.virtualChange', () => {
      content = 'Published 😀\nRevised text';
      update.fire(primary);
    }),
    command('test.virtualEdit', async () => {
      const editor = window.activeTextEditor;
      const edit = await editor.edit(builder => builder.insert(editor.selection.start, 'invalid'));
      return log({ edit, save: await editor.document.save() });
    }),
    command('test.virtualOpen', (value, inactive = false) => commands.executeCommand('vscode.open', Uri.parse(value),
      { preview: false, preserveFocus: inactive, viewColumn: inactive ? ViewColumn.Beside : ViewColumn.Active }, 'Snapshot')),
    command('test.virtualSelect', () => {
      const editor = window.activeTextEditor;
      const range = new Range(1, 0, 1, 7);
      editor.selection = new Selection(range.start, range.end);
      editor.revealRange(range);
    }),
  );
};
