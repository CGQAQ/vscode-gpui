const { commands, window, workspace, Uri, FileType, EventEmitter, TabInputTextDiff } = require('vscode');

exports.activate = async context => {
  const files = new EventEmitter();
  const after = Buffer.from('line one\nnew text\n');
  const command = commands.registerCommand;
  const action = verb => resource => window.showInformationMessage(verb + ' ' + resource.toString());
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
