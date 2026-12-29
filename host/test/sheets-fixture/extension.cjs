const { commands, window, workspace, EventEmitter, FileSystemError, FileType, Uri, WorkspaceEdit } = require('vscode');

// One page shows squares, one for each byte or letter, and where they come from.
const page = `<!doctype html><html><body style="margin:24px;font:16px sans-serif;color:var(--vscode-foreground)">
<p></p><main style="display:flex;flex-wrap:wrap;gap:8px"></main><script>
  const api = acquireVsCodeApi();
  addEventListener('message', ({ data: { title, colors } }) => {
    document.querySelector('p').textContent = title;
    document.querySelector('main').replaceChildren(...colors.map(color => {
      const square = document.createElement('div');
      square.style = 'width:48px;height:48px;border-radius:8px;background:hsl(' + color * 37 + ' 65% 50%)';
      return square;
    }));
  });
  api.postMessage('ready');
</script></body></html>`;

exports.activate = context => {
  const never = () => { throw FileSystemError.NoPermissions(); };
  const pages = new Map();
  let gone = 0;

  function show(panel, uri, add, state) {
    const update = () => panel.webview.postMessage(state());
    pages.set(panel, { uri, add });
    panel.webview.options = { enableScripts: true };
    panel.webview.onDidReceiveMessage(update);
    panel.onDidDispose(() => pages.delete(panel));
    panel.webview.html = page;
    return update;
  }

  const changes = new EventEmitter();
  const grid = {
    onDidChangeCustomDocument: changes.event,
    async openCustomDocument(uri, { backupId }) {
      return { uri, bytes: await workspace.fs.readFile(backupId ? Uri.parse(backupId) : uri), pages: new Set(), dispose() { gone++; } };
    },
    resolveCustomEditor(document, panel) {
      const change = bytes => {
        document.bytes = bytes;
        document.pages.forEach(update => update());
      };
      const add = () => {
        const { bytes } = document, next = Uint8Array.of(...bytes, bytes.length + 1);
        change(next);
        changes.fire({ document, label: 'Add', undo: () => change(bytes), redo: () => change(next) });
      };
      const update = show(panel, document.uri, add, () => ({ title: document.uri.scheme + ' ' + [...document.bytes], colors: [...document.bytes] }));
      document.pages.add(update);
      panel.onDidDispose(() => document.pages.delete(update));
    },
    saveCustomDocument: ({ uri, bytes }) => workspace.fs.writeFile(uri, bytes),
    saveCustomDocumentAs: ({ bytes }, target) => workspace.fs.writeFile(target, bytes),
    async revertCustomDocument(document) {
      document.bytes = await workspace.fs.readFile(document.uri);
      document.pages.forEach(update => update());
    },
    async backupCustomDocument({ bytes }, { destination }) {
      await workspace.fs.writeFile(destination, bytes);
      return { id: destination.toString(), delete: () => workspace.fs.delete(destination) };
    },
  };

  const sheet = {
    resolveCustomTextEditor(document, panel) {
      const { uri } = document;
      const add = () => {
        const edit = new WorkspaceEdit(), end = document.lineAt(document.lineCount - 1).range.end;
        edit.insert(uri, end, '+');
        return workspace.applyEdit(edit);
      };
      const update = show(panel, uri, add, () => {
        const text = document.getText();
        return { title: uri.scheme + ' ' + text, colors: [...text].map(letter => letter.charCodeAt(0)) };
      });
      const heard = workspace.onDidChangeTextDocument(event => { if (event.document === document) update(); });
      panel.onDidDispose(() => heard.dispose());
    },
  };

  // It shows both versions itself, in one page or in two.
  const both = {
    ...sheet,
    resolveCustomTextEditorInlineDiff({ original, modified }, panel) {
      const update = show(panel, modified.uri, undefined, () => {
        const texts = [original, modified].map(document => document.getText());
        return { title: texts.join(' → '), colors: [...texts.join('')].map(letter => letter.charCodeAt(0)) };
      });
      const heard = workspace.onDidChangeTextDocument(event => { if ([original, modified].includes(event.document)) update(); });
      panel.onDidDispose(() => heard.dispose());
    },
    resolveCustomTextEditorSideBySideDiff(documents, panels) {
      for (const side of ['original', 'modified']) {
        show(panels[side], documents[side].uri, undefined, () => {
          const text = documents[side].getText();
          return { title: side + ' ' + text, colors: [...text].map(letter => letter.charCodeAt(0)) };
        });
      }
    },
  };

  const several = { supportsMultipleEditorsPerDocument: true, webviewOptions: { retainContextWhenHidden: true } };
  context.subscriptions.push(
    workspace.registerFileSystemProvider('past', {
      onDidChangeFile: () => ({ dispose() {} }), watch: () => ({ dispose() {} }),
      stat: ({ path }) => ({ type: FileType.File, ctime: 0, mtime: 0, size: path.length }),
      readFile: ({ path }) => path.endsWith('.grid') ? Uint8Array.of(0, 1, 2) : new TextEncoder().encode('old'),
      writeFile: never, readDirectory: () => [], createDirectory: never, delete: never, rename: never,
    }, { isReadonly: true }),
    window.registerCustomEditorProvider('sheets.text', sheet, several),
    window.registerCustomEditorProvider('sheets.grid', grid, several),
    window.registerCustomEditorProvider('sheets.both', both, several),
    window.registerCustomEditorProvider('sheets.broken', { resolveCustomTextEditor() { throw new Error('This sheet is broken'); } }),
    commands.registerCommand('sheets.add', side => [...pages.values()].findLast(({ uri }) => (uri.scheme === 'file') === (side !== 'old'))?.add()),
    commands.registerCommand('sheets.columns', () => workspace.getConfiguration('diffEditor').update('renderSideBySide', true, true)),
    commands.registerCommand('sheets.state', () => window.showInformationMessage(JSON.stringify({
      pages: [...pages].map(([{ active, visible, viewColumn }, { uri }]) => [uri.toString(), visible, active, viewColumn]),
      texts: workspace.textDocuments.map(({ uri }) => uri.toString()), gone,
    }))),
  );
};
