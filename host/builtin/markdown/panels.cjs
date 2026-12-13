const { randomBytes } = require('node:crypto');
const { basename, isAbsolute, relative, sep } = require('node:path');
const { realpath, stat } = require('node:fs/promises');

const viewType = 'markdown.preview';
const markdown = doc => doc?.uri.scheme === 'file' && doc.languageId === 'markdown' && !doc.isClosed;
const validLine = n => Number.isSafeInteger(n) && n >= 0;
const title = (doc, locked) => 'Preview ' + basename(doc.uri.fsPath) + (locked ? ' (Locked)' : '');

module.exports = function registerPreviews(v, context, query) {
  const panels = new Set();
  const active = () => [...panels].find(p => p.panel.active);
  const folder = uri => v.workspace.getWorkspaceFolder(uri)?.uri;
  const options = root => ({ enableScripts: true, enableCommandUris: false, localResourceRoots: root ? [root] : [] });
  const config = doc => v.workspace.getConfiguration('markdown.preview', doc);
  let disposed = false;
  const syncFocus = () => !disposed && v.commands.executeCommand('setContext', 'markdownPreviewFocus', !!active());
  const findDoc = uri => v.workspace.textDocuments.find(doc => doc.uri.toString() === uri.toString());
  const findEditor = uri => v.window.visibleTextEditors.find(e => e.document.uri.toString() === uri.toString());

  function scroll(p, line) {
    if (!validLine(line) || !config(p.doc).get('scrollPreviewWithEditor', true)) return;
    if (!p.ready) p.pendingLine = line;
    else void p.panel.webview.postMessage({ type: 'scroll', line, version: p.version });
  }

  // A render and its links are a single snapshot. Invalidate the old snapshot
  // immediately, including while waiting for the debounce timer or the worker.
  function schedule(p, doc, line, delay = 0) {
    clearTimeout(p.timer);
    const version = ++p.version;
    const { panel, locked } = p;
    if (doc !== p.doc) p.pendingLine = undefined;
    p.doc = doc;
    p.targets = [];
    p.ready = false;
    const sourceVersion = doc.version;
    const current = () => panels.has(p) && version === p.version && sourceVersion === doc.version;
    const draw = async () => {
      const cfg = config(doc);
      const result = await query(doc, 'preview', {
        version, locked, line, nonce: randomBytes(18).toString('hex'), cspSource: panel.webview.cspSource,
        breaks: cfg.get('breaks', false), linkify: cfg.get('linkify', true), typographer: cfg.get('typographer', false),
      }, { get isCancellationRequested() { return !current(); } });
      if (!current()) return;
      const root = folder(doc.uri);
      if (root?.toString() !== p.root?.toString()) {
        p.root = root;
        panel.webview.options = options(root);
      }
      panel.title = title(doc, locked);
      p.targets = result?.targets ?? [];
      panel.webview.html = result?.html ?? '<p>Unable to preview this document. Check its size and try Refresh Preview.</p>';
    };
    if (delay) p.timer = setTimeout(draw, delay);
    else return draw();
  }

  function showSource(p, line) {
    if (!p) return;
    const at = validLine(line) ? new v.Position(Math.min(line, p.doc.lineCount - 1), 0) : undefined;
    return v.window.showTextDocument(p.doc.uri, {
      viewColumn: findEditor(p.doc.uri)?.viewColumn ?? p.column ?? v.ViewColumn.Active,
      selection: at && new v.Range(at, at),
    });
  }

  async function receive(p, message) {
    const { version, doc } = p;
    if (!panels.has(p) || message?.version !== version) return;
    if (message.type === 'ready') {
      p.ready = true;
      scroll(p, p.pendingLine);
      p.pendingLine = undefined;
    } else if (message.type === 'reveal' && validLine(message.line) && config(doc).get('doubleClickToSwitchToEditor', true)) {
      await showSource(p, message.line);
    } else if (message.type === 'open' && Number.isSafeInteger(message.index)) {
      // The page sends only an index. No URL supplied by a message is executed.
      const href = p.targets[message.index];
      if (!href || href.length > 8192 || /[\x00-\x1f\\]|^\/\//.test(href)) return;
      if (/^https:\/\//i.test(href)) {
        const target = new URL(href);
        if (!target.username && !target.password) await v.commands.executeCommand('vscode.open', v.Uri.parse(target.href));
        return;
      }
      if (/^[a-z][\w+.-]*:/i.test(href)) return;
      const target = await query(doc, 'previewLink', { href });
      if (!target || !panels.has(p) || p.version !== version) return;
      const uri = v.Uri.parse(target.uri);
      const pos = target.position && new v.Position(target.position.line, target.position.character);
      await v.window.showTextDocument(uri, {
        viewColumn: findEditor(uri)?.viewColumn ?? findEditor(doc.uri)?.viewColumn ?? p.column ?? v.ViewColumn.Active,
        selection: pos && new v.Range(pos, pos),
      });
    }
  }

  function attach(panel, doc, locked, line, column) {
    const p = { panel, doc, column, locked, root: folder(doc.uri), version: 0 };
    panels.add(p);
    panel.onDidDispose(() => {
      clearTimeout(p.timer);
      panels.delete(p);
      void syncFocus();
    });
    panel.onDidChangeViewState(syncFocus);
    panel.webview.onDidReceiveMessage(message => {
      receive(p, message).catch(error => v.window.showWarningMessage('Markdown preview: ' + error.message));
    });
    void syncFocus();
    return schedule(p, doc, line);
  }

  function open(side = false, locked = false) {
    const editor = v.window.activeTextEditor;
    if (!markdown(editor?.document)) return;
    const { document: doc, viewColumn: column } = editor;
    const target = side ? v.ViewColumn.Beside : v.ViewColumn.Active;
    const line = editor.selection.active.line;
    const p = [...panels].find(p => p.locked === locked && (!locked || p.doc === doc)
      && (side ? p.panel.viewColumn !== column : p.panel.viewColumn === column));
    if (p) {
      p.panel.reveal(p.panel.viewColumn);
      p.column = column;
      if (p.doc !== doc) return schedule(p, doc, line);
      return scroll(p, line);
    }
    const panel = v.window.createWebviewPanel(viewType, title(doc, locked), target, {
      ...options(folder(doc.uri)), retainContextWhenHidden: true,
    });
    return attach(panel, doc, locked, line, column);
  }

  async function restore(panel, state) {
    // Recreate the preview from a current workspace document. Never trust
    // serialized markup, resource roots, or paths outside the workspace.
    let doc;
    try {
      const uri = v.Uri.parse(state.source, true);
      if (uri.scheme !== 'file' || uri.authority || uri.query || uri.fragment || uri.path.startsWith('//')) return panel.dispose();
      const root = folder(uri);
      if (!root) return panel.dispose();
      const path = await realpath(uri.fsPath);
      const rel = relative(await realpath(root.fsPath), path);
      if (isAbsolute(rel) || rel === '..' || rel.startsWith('..' + sep) || !(await stat(path)).isFile()) return panel.dispose();
      doc = findDoc(uri) ?? await v.workspace.openTextDocument(uri);
    } catch { return panel.dispose(); }
    if (!markdown(doc)) return panel.dispose();
    panel.webview.options = options(folder(doc.uri));
    return attach(panel, doc, state.locked === true, validLine(state.line) ? state.line : 0, findEditor(doc.uri)?.viewColumn);
  }

  const register = (name, fn) => v.commands.registerCommand('markdown.' + name, fn);
  context.subscriptions.push(
    register('showPreview', () => open()),
    register('showPreviewToSide', () => open(true)),
    register('showLockedPreviewToSide', () => open(true, true)),
    register('togglePreview', () => active() ? showSource(active()) : open()),
    register('showSource', () => showSource(active())),
    register('preview.toggleLock', () => {
      const p = active();
      if (!p) return;
      p.locked = !p.locked;
      return schedule(p, p.doc);
    }),
    register('preview.refresh', () => {
      for (const p of panels) if (p === active() || p.doc === v.window.activeTextEditor?.document) schedule(p, p.doc);
    }),
    v.window.registerWebviewPanelSerializer(viewType, { deserializeWebviewPanel: restore }),
    v.workspace.onDidChangeTextDocument(({ document, contentChanges }) => {
      if (contentChanges.length) for (const p of panels) if (p.doc === document) schedule(p, document, undefined, 130);
    }),
    v.workspace.onDidOpenTextDocument(doc => {
      if (!markdown(doc)) return;
      for (const p of panels) if (p.doc.uri.toString() === doc.uri.toString()) schedule(p, doc);
    }),
    v.workspace.onDidChangeConfiguration(event => {
      for (const p of panels) if (event.affectsConfiguration('markdown.preview', p.doc)) schedule(p, p.doc);
    }),
    v.window.onDidChangeActiveTextEditor(editor => {
      if (!markdown(editor?.document)) return;
      for (const p of panels) {
        if (p.locked && p.doc !== editor.document) continue;
        p.column = editor.viewColumn;
        if (p.doc !== editor.document) schedule(p, editor.document, editor.selection.active.line);
      }
    }),
    v.window.onDidChangeTextEditorSelection(({ textEditor, selections }) => {
      for (const p of panels) if (p.doc === textEditor.document) scroll(p, selections[0]?.active.line);
    }),
    { dispose() {
      // The extension host has disconnected before deactivation. Closing the
      // last preview must not request another workbench context update.
      disposed = true;
      for (const p of panels) p.panel.dispose();
    } },
  );
};
