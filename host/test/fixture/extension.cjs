// A black-box test fixture. Uses only ordinary public VS Code APIs.
const { commands, languages, workspace, window, Position, Range, Diagnostic, Selection,
  CompletionItem, SnippetString, TextEdit, WorkspaceEdit, Uri, ViewColumn } = require('vscode');
const { basename } = require('node:path');

exports.activate = context => {
  console.log('Fixture activated');
  const register = (id, fn) => context.subscriptions.push(commands.registerCommand('test.' + id, fn));
  const message = value => window.showInformationMessage(JSON.stringify(value));
  let watchingExplorer = false;
  register('watchExplorer', () => {
    if (!watchingExplorer) {
      watchingExplorer = true;
      const name = uri => basename(uri.fsPath);
      context.subscriptions.push(
        workspace.onDidCreateFiles(({ files }) => window.showInformationMessage('Explorer create ' + name(files[0]))),
        workspace.onDidRenameFiles(({ files: [{ oldUri, newUri }] }) =>
          window.showInformationMessage('Explorer rename ' + name(oldUri) + ' -> ' + name(newUri))),
        workspace.onDidDeleteFiles(({ files }) => window.showInformationMessage('Explorer delete ' + name(files[0]))),
      );
    }
    return window.showInformationMessage('Explorer ready');
  });
  register('liveGroups', () => window.showInformationMessage('Live groups ' + JSON.stringify({
    groups: window.tabGroups.all.map(g => [g.viewColumn, g.isActive, g.activeTab?.label ?? null, g.tabs.map(t => t.label)]),
    visible: window.visibleTextEditors.map(e => [e.viewColumn, basename(e.document.fileName)]).sort((a, b) => a[0] - b[0]),
    active: window.activeTextEditor ? basename(window.activeTextEditor.document.fileName) : null,
  })));
  register('showBeside', async () => {
    const uri = Uri.joinPath(workspace.workspaceFolders[0].uri, 'Cargo.toml');
    const editor = await window.showTextDocument(uri, { viewColumn: ViewColumn.Beside, preserveFocus: true });
    return window.showInformationMessage('Opened beside ' + editor.document.fileName);
  });
  register('open', async () => {
    const uri = Uri.joinPath(workspace.workspaceFolders[0].uri, 'test.js');
    const document = await workspace.openTextDocument(uri);
    const editor = await window.showTextDocument(document);
    return message(editor.document.getText());
  });
  register('document', () => {
    const { document: d, selection } = window.activeTextEditor;
    return message([d.getText(), d.languageId, d.version, d.isDirty, selection.active.character]);
  });
  register('edit', async () => {
    const editor = window.activeTextEditor;
    const ok = await editor.edit(builder => builder.replace(editor.selection, 'ok'));
    if (!ok) return message('failed');
    const bulk = new WorkspaceEdit();
    bulk.insert(editor.document.uri, new Position(1, 0), 'X');
    if (!await workspace.applyEdit(bulk)) return message('failed');
    editor.selection = new Selection(1, 0, 1, 1);
    if (!await editor.document.save()) return message('failed');
    return message([editor.document.getText(), editor.document.isDirty]);
  });
  register('ui', async () => {
    const label = await window.showQuickPick(['a', 'b'], { title: 'Choose' });
    const text = await window.showInputBox({ placeHolder: 'Text' });
    return message([label, text]);
  });
  register('panelBeside', () => {
    const panel = window.createWebviewPanel('test.beside', 'Beside', {
      viewColumn: ViewColumn.Beside, preserveFocus: true,
    }, { enableScripts: true });
    panel.webview.onDidReceiveMessage(({ width, height }) =>
      window.showInformationMessage('Beside viewport ' + width + 'x' + height));
    panel.webview.html = `<p>Extension webview beside the active file</p>
      <script>
        const api = acquireVsCodeApi();
        const report = () => api.postMessage({ width: innerWidth, height: innerHeight });
        addEventListener('resize', report);
        report();
      </script>`;
    panel.onDidChangeViewState(({ webviewPanel: p }) =>
      window.showInformationMessage('Beside panel ' + JSON.stringify([p.viewColumn, p.visible, p.active])));
  });
  register('panel', () => {
    const panel = window.createWebviewPanel('test', 'Panel', ViewColumn.One, { enableScripts: true });
    const resource = Uri.joinPath(context.extensionUri, 'a b.js');
    panel.webview.html = panel.webview.cspSource + ' ' + panel.webview.asWebviewUri(resource);
    panel.webview.onDidReceiveMessage(value => panel.webview.postMessage({ echoed: value }));
    panel.onDidDispose(() => message('disposed'));
    panel.onDidChangeViewState(() => message([panel.visible, panel.active]));
  });
  register('state', async () => {
    const count = context.workspaceState.get('count', 0) + 1;
    await context.workspaceState.update('count', count);
    const files = await workspace.findFiles('**/*.js');
    const content = await workspace.fs.readFile(files[0]);
    return message([count, workspace.getConfiguration('test').get('setting'), Buffer.from(content).toString()]);
  });
  const status = window.createStatusBarItem();
  status.text = 'Ready';
  status.command = 'test.document';
  status.show();
  const output = window.createOutputChannel('Fixture');
  output.appendLine('output ready');
  const diagnostics = languages.createDiagnosticCollection('fixture');
  const doc = window.activeTextEditor?.document;
  function publishMarker() {
    if (doc) diagnostics.set(doc.uri, [new Diagnostic(new Range(0, 2, 0, 4), 'Marker')]);
  }
  publishMarker();
  register('refreshMarker', publishMarker);
  context.subscriptions.push(
    status, output, diagnostics,
    window.registerWebviewViewProvider('test.view', {
      resolveWebviewView(view) {
        view.webview.options = { enableScripts: true, localResourceRoots: [] };
        view.webview.html = '<main>View</main>';
        view.onDidChangeVisibility(() => message(view.visible));
        view.onDidDispose(() => message('view disposed'));
      },
    }),
    workspace.onDidSaveTextDocument(d => output.appendLine('saved ' + d.version)),
    languages.registerDocumentFormattingEditProvider('javascript', {
      provideDocumentFormattingEdits(d) { return [TextEdit.replace(d.lineAt(1).range, 'formatted')]; },
    }),
    languages.registerCompletionItemProvider('javascript', {
      provideCompletionItems() {
        const item = new CompletionItem('example');
        item.insertText = new SnippetString('example(${1:arg})');
        item.detail = 'detail';
        return [item];
      },
    }),
  );
};
