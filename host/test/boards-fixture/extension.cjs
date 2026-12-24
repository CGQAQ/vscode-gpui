const { commands, window, workspace, EventEmitter, FileSystemError, FileType, Uri, WorkspaceEdit } = require('vscode');

// One page shows squares, one for each byte or letter.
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
    api.postMessage({ shows: title });
  });
  addEventListener('keydown', ({ key }) => { if (key === '+') api.postMessage('add'); });
  api.postMessage('ready');
</script></body></html>`;

exports.activate = context => {
  const memo = new Map([['/far.paint', Uint8Array.of(1, 2, 3)]]);
  const never = () => { throw FileSystemError.NoPermissions(); };
  // The status bar says what the pages show, in the order in which they opened.
  const status = window.createStatusBarItem(), shown = new Map();
  const tell = () => { status.text = 'boards: ' + [...shown.values()].join(' · '); };
  status.show();
  let front;

  function show(panel, add, state) {
    const update = () => panel.webview.postMessage(state());
    const look = () => { if (panel.active) front = add; };
    panel.webview.options = { enableScripts: true };
    panel.webview.onDidReceiveMessage(message => {
      if (message === 'add') return add();
      if (!message.shows) return update();
      shown.set(panel, message.shows);
      tell();
    });
    panel.onDidDispose(() => { shown.delete(panel); tell(); });
    panel.onDidChangeViewState(look);
    look();
    panel.webview.html = page;
    return update;
  }

  const pictures = (changes = new EventEmitter()) => ({
    onDidChangeCustomDocument: changes.event,
    async openCustomDocument(uri, { untitledDocumentData }) {
      const bytes = uri.scheme === 'untitled' ? untitledDocumentData ?? Uint8Array.of(7) : await workspace.fs.readFile(uri);
      return { uri, bytes, pages: new Set(), dispose() { this.gone = true; } };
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
      const update = show(panel, add, () => ({
        title: document.bytes.length + ' squares in ' + document.pages.size + ' pages', colors: [...document.bytes],
      }));
      document.pages.add(update);
      document.pages.forEach(update => update());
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
  });

  const list = {
    resolveCustomTextEditor(document, panel) {
      const add = () => {
        const edit = new WorkspaceEdit(), end = document.lineAt(document.lineCount - 1).range.end;
        edit.insert(document.uri, end, '+');
        return workspace.applyEdit(edit);
      };
      const update = show(panel, add, () => {
        const text = document.getText();
        return { title: text, colors: [...text].map(letter => letter.charCodeAt(0)) };
      });
      const heard = workspace.onDidChangeTextDocument(event => { if (event.document === document) update(); });
      panel.onDidDispose(() => heard.dispose());
    },
  };

  const several = { supportsMultipleEditorsPerDocument: true, webviewOptions: { retainContextWhenHidden: true } };
  context.subscriptions.push(
    status,
    workspace.registerFileSystemProvider('memo', {
      onDidChangeFile: () => ({ dispose() {} }), watch: () => ({ dispose() {} }),
      stat({ path }) {
        if (!memo.has(path)) throw FileSystemError.FileNotFound();
        return { type: FileType.File, ctime: 0, mtime: 0, size: memo.get(path).length };
      },
      readFile: ({ path }) => memo.get(path) ?? new Uint8Array(),
      writeFile({ path }, bytes) { memo.set(path, bytes); },
      readDirectory: () => [], createDirectory: never, delete: never, rename: never,
    }),
    window.registerCustomEditorProvider('boards.list', list),
    window.registerCustomEditorProvider('boards.paint', pictures(), several),
    window.registerCustomEditorProvider('boards.single', pictures()),
    commands.registerCommand('boards.new', name =>
      commands.executeCommand('vscode.openWith', Uri.file(name).with({ scheme: 'untitled' }), 'boards.paint')),
    commands.registerCommand('boards.far', () => commands.executeCommand('vscode.open', Uri.parse('memo:/far.paint'))),
    commands.registerCommand('boards.add', () => front?.()),
    commands.registerCommand('boards.memo', () => [...memo.get('/far.paint')].join()),
  );
};
