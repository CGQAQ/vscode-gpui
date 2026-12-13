const { commands, workspace, window, Uri, Range } = require('vscode');

exports.activate = context => {
  let formatter;
  const show = resource => window.showTextDocument(Uri.parse(resource), {
    preview: false, selection: new Range(0, 0, 0, 3),
  });
  context.subscriptions.push(
    workspace.registerTextDocumentContentProvider('bundle', {
      provideTextDocumentContent: uri => 'Contents of ' + uri.path,
    }),
    commands.registerCommand('test.labelsPair', async () => {
      await show('bundle://north/one/readme');
      await show('bundle://south/two/readme');
    }),
    commands.registerCommand('test.labelsOpen', (uri, title) => title
      ? commands.executeCommand('vscode.open', Uri.parse(uri), { preview: false }, title)
      : show(uri)),
    commands.registerCommand('test.labelsInstall', (options = {}) => {
      formatter = workspace.registerResourceLabelFormatter({
        scheme: 'bundle', authority: '*',
        formatting: { label: 'Workspace/${authoritySuffix}${path}.live', separator: '/' },
        ...options,
      });
      context.subscriptions.push(formatter);
    }),
    commands.registerCommand('test.labelsRemove', () => formatter.dispose()),
    commands.registerCommand('test.labelsInspect', () => window.showInformationMessage(JSON.stringify({
      names: window.tabGroups.activeTabGroup.tabs.map(t => t.label),
      active: window.activeTextEditor.document.uri.toString(),
      selected: window.activeTextEditor.document.getText(window.activeTextEditor.selection),
    }))),
  );
};
