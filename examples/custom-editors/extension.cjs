const vscode = require('vscode');

exports.activate = context => {
  const changes = new vscode.EventEmitter();
  const views = new Set();
  function mount(panel, mode, snapshot, edit) {
    views.add(panel);
    const root = context.extensionUri;
    const web = panel.webview;
    web.options = { enableScripts: true, localResourceRoots: [root] };
    const file = name => web.asWebviewUri(vscode.Uri.joinPath(root, name));
    const update = () => web.postMessage({ mode, ...snapshot() });
    web.onDidReceiveMessage(async message => {
      if (message.type === 'ready') await update();
      if (message.type === 'edit') await edit(message);
    });
    panel.onDidDispose(() => views.delete(panel));
    web.html = `<!doctype html><html lang="en"><head>
      <meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src ${web.cspSource}; style-src ${web.cspSource}">
      <link rel="stylesheet" href="${file('editor.css')}">
      <script defer src="${file('editor.js')}"></script></head>
      <body><main><h1></h1><p></p><section></section></main></body></html>`;
    return update;
  }

  const checklist = {
    resolveCustomTextEditor(document, panel) {
      const snapshot = () => ({
        version: document.version, dirty: document.isDirty,
        items: document.getText().split(/\r?\n/).flatMap((line, index) => {
          const match = /^(\s*[-*] \[)([ xX])\]\s*(.*)/.exec(line);
          return match ? [{ index, checked: match[2] !== ' ', label: match[3] }] : [];
        }),
      });
      const update = mount(panel, 'checklist', snapshot, async ({ index, version }) => {
        if (version !== document.version || !Number.isInteger(index) || index < 0 || index >= document.lineCount) return;
        const match = /^(\s*[-*] \[)([ xX])\]/.exec(document.lineAt(index).text);
        if (!match) return;
        const col = match[1].length;
        const edit = new vscode.WorkspaceEdit();
        edit.replace(document.uri, new vscode.Range(index, col, index, col + 1), match[2] === ' ' ? 'x' : ' ');
        if (!await vscode.workspace.applyEdit(edit)) await update();
      });
      const change = vscode.workspace.onDidChangeTextDocument(event => {
        if (event.document === document) update();
      });
      const save = vscode.workspace.onDidSaveTextDocument(saved => {
        if (saved === document) update();
      });
      panel.onDidDispose(() => { change.dispose(); save.dispose(); });
    },
  };

  const hex = {
    onDidChangeCustomDocument: changes.event,
    async openCustomDocument(uri, { backupId }) {
      const bytes = await vscode.workspace.fs.readFile(backupId ? vscode.Uri.parse(backupId) : uri);
      return { uri, bytes, dispose() { this.bytes = undefined; } };
    },
    resolveCustomEditor(document, panel) {
      let page = 0;
      const snapshot = () => ({
        length: document.bytes.length, offset: page, bytes: Array.from(document.bytes.subarray(page, page + 256)),
      });
      const update = mount(panel, 'hex', snapshot, ({ index, value }) => {
        if (!Number.isInteger(index) || index < 0 || index >= document.bytes.length ||
          !Number.isInteger(value) || value < 0 || value > 255) return;
        const before = document.bytes[index];
        if (value === before) return;
        const apply = byte => { document.bytes[index] = byte; update(); };
        apply(value);
        changes.fire({ document, label: 'Change byte', undo: () => apply(before), redo: () => apply(value) });
      });
      panel.webview.onDidReceiveMessage(({ type, offset }) => {
        if (type === 'page' && Number.isInteger(offset) && offset >= 0 && offset < document.bytes.length) {
          page = offset;
          update();
        }
      });
      document.refresh = update;
    },
    saveCustomDocument: doc => vscode.workspace.fs.writeFile(doc.uri, doc.bytes),
    saveCustomDocumentAs: (doc, dest) => vscode.workspace.fs.writeFile(dest, doc.bytes),
    async revertCustomDocument(doc) {
      doc.bytes = await vscode.workspace.fs.readFile(doc.uri);
      doc.refresh();
    },
    async backupCustomDocument(doc, { destination }) {
      await vscode.workspace.fs.writeFile(destination, doc.bytes);
      return { id: destination.toString(), delete: () => vscode.workspace.fs.delete(destination) };
    },
  };

  context.subscriptions.push(
    changes,
    vscode.window.registerCustomEditorProvider('sample.checklist', checklist),
    vscode.window.registerCustomEditorProvider('sample.tasks', checklist),
    vscode.window.registerCustomEditorProvider('sample.hex', hex),
    vscode.commands.registerCommand('sample.editFirst', () => {
      const panel = [...views].find(view => view.active);
      return panel?.webview.postMessage({ command: 'editFirst' });
    }),
    vscode.commands.registerCommand('sample.tasks.open', () => {
      const uri = vscode.window.activeTextEditor?.document.uri;
      if (uri) return vscode.commands.executeCommand('vscode.openWith', uri, 'sample.tasks');
    }),
  );
};
