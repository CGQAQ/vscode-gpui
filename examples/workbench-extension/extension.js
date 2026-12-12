const { randomBytes } = require('node:crypto');
const { basename } = require('node:path');
const vscode = require('vscode');

exports.activate = context => {
  require('./plaintext').register(context);
  const refresh = new vscode.EventEmitter();
  context.subscriptions.push(
    refresh,
    vscode.workspace.onDidOpenTextDocument(() => refresh.fire()),
    vscode.workspace.onDidCloseTextDocument(() => refresh.fire()),
    vscode.window.registerTreeDataProvider('gpui.documents', {
      onDidChangeTreeData: refresh.event,
      getChildren: () => vscode.workspace.textDocuments.filter(doc => doc.uri.scheme === 'file'),
      getTreeItem(doc) {
        const item = new vscode.TreeItem(basename(doc.fileName));
        item.description = doc.languageId;
        item.tooltip = doc.fileName;
        item.command = { command: 'vscode.open', title: 'Open', arguments: [doc.uri] };
        return item;
      },
    }),
    vscode.commands.registerCommand('gpui.inspectDocument', inspectDocument),
    vscode.commands.registerCommand('gpui.uppercaseSelection', uppercaseSelection),
  );
};

async function uppercaseSelection() {
  const editor = vscode.window.activeTextEditor;
  const ranges = editor?.selections.filter(range => !range.isEmpty);
  if (!ranges?.length) {
    return vscode.window.showInformationMessage('Select some text in the editor first.');
  }
  const applied = await editor.edit(edit => {
    for (const range of ranges) {
      edit.replace(range, editor.document.getText(range).toUpperCase());
    }
  });
  if (!applied) {
    return vscode.window.showWarningMessage('The document changed. Select the text and try again.');
  }
  vscode.window.setStatusBarMessage('Converted selection to uppercase', 2500);
}

function inspectDocument() {
  const editor = vscode.window.activeTextEditor;
  if (!editor) return vscode.window.showInformationMessage('Open a text file to inspect it.');

  // The panel takes focus, so keep the original document and its latest selection.
  const doc = editor.document;
  let selection = editor.selection;
  const panel = vscode.window.createWebviewPanel(
    'gpui.documentInspector', 'Document Inspector', vscode.ViewColumn.Beside,
    { enableScripts: true, localResourceRoots: [] },
  );
  const tracker = vscode.window.onDidChangeTextEditorSelection(event => {
    if (event.textEditor.document === doc) selection = event.selections[0];
  });
  panel.onDidDispose(() => tracker.dispose());
  panel.webview.onDidReceiveMessage(async message => {
    if (message?.type !== 'refresh') return;
    if (doc.isClosed) return panel.webview.postMessage({ type: 'closed' });

    const text = doc.getText();
    const range = doc.validateRange(selection);
    const selected = doc.getText(range);
    const preview = selected.length > 600 ? selected.slice(0, 600) + '…' : selected;
    let words = 0;
    const word = /\S+/gu;
    while (word.test(text)) words++;
    const delivered = await panel.webview.postMessage({
      type: 'stats', name: basename(doc.fileName), language: doc.languageId,
      modified: doc.isDirty, lines: doc.lineCount, bytes: Buffer.byteLength(text),
      words, preview,
      line: range.start.line + 1, column: range.start.character + 1,
    });
    if (delivered) vscode.window.setStatusBarMessage('Document Inspector updated', 2000);
  });
  panel.webview.html = inspectorHtml();
}

function inspectorHtml() {
  const nonce = randomBytes(16).toString('hex');
  return `<!doctype html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <meta http-equiv="Content-Security-Policy"
    content="default-src 'none'; style-src 'nonce-${nonce}'; script-src 'nonce-${nonce}'">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Document Inspector</title>
  <style nonce="${nonce}">
    body { margin: 0 auto; padding: 36px 24px; max-width: 640px; color: var(--vscode-foreground);
      background: var(--vscode-editor-background); font: var(--vscode-font-size)/1.5 var(--vscode-font-family); }
    header, footer { display: flex; align-items: center; justify-content: space-between; gap: 16px; }
    h1 { font-size: 22px; font-weight: 500; margin: 0; overflow-wrap: anywhere; }
    h2, dt { font-weight: 500; font-size: 12px; color: var(--vscode-descriptionForeground); margin: 0; }
    button { border: none; padding: 6px 14px; border-radius: 3px; font: inherit; cursor: pointer;
      color: var(--vscode-button-foreground); background: var(--vscode-button-background); }
    button:hover { background: var(--vscode-button-hoverBackground); }
    button:focus-visible { outline: 1px solid var(--vscode-focusBorder); outline-offset: 3px; }
    dl { display: flex; flex-wrap: wrap; gap: 20px; margin: 24px 0; padding: 20px 0;
      border-block: 1px solid var(--vscode-panel-border); }
    dl div { flex: 1; }
    dd { margin: 0; font-size: 24px; font-variant-numeric: tabular-nums; }
    pre { margin: 10px 0 24px; padding: 14px; background: var(--vscode-textCodeBlock-background);
      font-family: var(--vscode-editor-font-family); white-space: pre-wrap; overflow-wrap: anywhere; }
    footer, #language { color: var(--vscode-descriptionForeground); }
  </style>
</head>
<body>
  <header>
    <div><h1 id="name">Document Inspector</h1><span id="language"></span></div>
    <button id="refresh">Refresh</button>
  </header>
  <main>
    <dl>
      <div><dt>Lines</dt><dd id="lines">—</dd></div>
      <div><dt>Words</dt><dd id="words">—</dd></div>
      <div><dt>UTF-8 bytes</dt><dd id="bytes">—</dd></div>
    </dl>
    <h2 id="selection">Selection</h2>
    <pre id="preview">Reading the document…</pre>
  </main>
  <footer><span id="status" role="status"></span><span id="theme"></span></footer>
  <script nonce="${nonce}">
    const api = acquireVsCodeApi();
    const element = id => document.getElementById(id);
    const refresh = () => api.postMessage({ type: 'refresh' });
    element('refresh').addEventListener('click', refresh);
    window.addEventListener('message', ({ data }) => {
      if (data.type === 'closed') {
        document.querySelector('main').hidden = true;
        element('refresh').hidden = true;
        element('status').textContent = 'The document has been closed.';
        return;
      }
      if (data.type !== 'stats') return;
      // Document content is untrusted. Never interpolate it into HTML.
      element('name').textContent = data.name;
      element('language').textContent = data.language + (data.modified ? ' · Unsaved changes' : '');
      for (const id of ['lines', 'words', 'bytes']) element(id).textContent = data[id].toLocaleString();
      element('selection').textContent = 'Selection · Ln ' + data.line + ', Col ' + data.column;
      element('preview').textContent = data.preview || 'Select text in the editor, then refresh.';
      element('status').textContent = 'Updated ' + new Date().toLocaleTimeString();
    });
    document.addEventListener('DOMContentLoaded', () => {
      element('theme').textContent = document.body.dataset.vscodeThemeName || document.body.dataset.vscodeThemeId || '';
      refresh();
    });
  </script>
</body>
</html>`;
}
