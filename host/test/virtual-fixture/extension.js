const { commands, window, workspace, Uri, EventEmitter, Range, Selection, ViewColumn, TabInputText } = require('vscode');

exports.activate = context => {
  registerFiles(context);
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

function registerFiles(context) {
  const { FileType, FileChangeType, FilePermission, WorkspaceEdit, Position } = require('vscode');
  const uri = Uri.parse('scratch://project/notes.txt?ref=main#v1');
  const changed = new EventEmitter();
  const encode = text => Buffer.from('\uFEFF' + text, 'utf16le').swap16();
  let bytes = encode('Hello 😀\r\nWorld');
  let writes = 0, saves = 0, locked = false, delay, resume;
  const log = data => window.showInformationMessage(JSON.stringify(data));
  const open = resource => window.showTextDocument(resource, { preview: true, viewColumn: ViewColumn.Beside });
  context.subscriptions.push(
    changed,
    workspace.registerFileSystemProvider('scratch', {
      onDidChangeFile: changed.event, watch() {}, readDirectory: () => [],
      stat: resource => ({ type: FileType.File, size: bytes.length, ctime: 1, mtime: writes,
        permissions: locked || resource.path === '/locked.txt' ? FilePermission.Readonly : undefined }),
      readFile: () => bytes,
      async writeFile(resource, data, opts) {
        if (delay) { void log({ writing: true }); await delay; }
        if (resource.toString() !== uri.toString() || opts.create || !opts.overwrite || locked) throw new Error('Unexpected write');
        bytes = Buffer.from(data);
        writes++;
        changed.fire([{ type: FileChangeType.Changed, uri }]);
      },
      delete() {}, rename() {}, createDirectory() {},
    }),
    workspace.onDidSaveTextDocument(doc => { if (doc.uri.scheme === 'scratch') saves++; }),
    commands.registerCommand('test.fileSystems', () => log(['file', 'scratch', 'nowhere'].map(scheme =>
      workspace.fs.isWritableFileSystem(scheme) ?? null))),
    commands.registerCommand('test.openScratch', () => open(uri)),
    commands.registerCommand('test.delayScratch', () => { delay = new Promise(resolve => { resume = resolve; }); }),
    commands.registerCommand('test.resumeScratch', () => { delay = undefined; resume(); }),
    commands.registerCommand('test.lockScratch', () => { locked = true; }),
    commands.registerCommand('test.scratchEdit', async () => {
      const editor = window.activeTextEditor;
      const edit = await editor.edit(builder => builder.replace(new Range(0, 6, 0, 8), 'there'));
      if (!edit) return log({ edit });
      const changes = new WorkspaceEdit();
      changes.insert(uri, new Position(1, 5), '!');
      const applied = await workspace.applyEdit(changes);
      await log({ edit, applied, saved: await editor.document.save() });
    }),
    commands.registerCommand('test.scratchExternal', () => {
      bytes = encode('External');
      changed.fire([{ type: FileChangeType.Changed, uri }]);
    }),
    commands.registerCommand('test.scratchInfo', () => {
      const doc = window.activeTextEditor.document;
      return log({ dirty: doc.isDirty, text: doc.getText(), encoding: doc.encoding,
        hex: bytes.toString('hex'), writes, saves });
    }),
  );
}
