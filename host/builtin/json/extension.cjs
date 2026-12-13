const v = require('vscode');
const { join } = require('node:path');
const { Worker } = require('node:worker_threads');

const selector = ['json', 'jsonc'].map(language => ({ scheme: 'file', language }));
const supported = doc => selector.some(s => s.scheme === doc.uri.scheme && s.language === doc.languageId);
const folderOf = uri => v.workspace.getWorkspaceFolder(uri)?.uri.fsPath;
const config = doc => v.workspace.getConfiguration('json', doc.uri);
const position = ({ line, character }) => ({ line, character });
const span = range => ({ start: position(range.start), end: position(range.end) });
const range = ({ start, end }) => new v.Range(start.line, start.character, end.line, end.character);
const edit = item => v.TextEdit.replace(range(item.range), item.newText);

function snapshot(doc, method, params) {
  const text = doc.getText();
  if (text.length > 2 * 1024 * 1024) return;
  const root = folderOf(doc.uri);
  const folders = v.workspace.workspaceFolders?.map(folder => folder.uri.fsPath) ?? [];
  const schemas = config(doc).get('schemas');
  const opened = new Map();
  let remaining = 4 * 1024 * 1024;
  if (root && ['hover', 'complete', 'validate', 'colors'].includes(method)) {
    for (const other of v.workspace.textDocuments) {
      if (other.uri.scheme !== 'file' || !/\.jsonc?$/i.test(other.uri.fsPath) || folderOf(other.uri) !== root) continue;
      const value = other.getText();
      const length = value.length > 512 * 1024 ? Infinity : Buffer.byteLength(value);
      const fits = length <= Math.min(remaining, 512 * 1024);
      opened.set(other.uri.fsPath, fits ? value : null);
      if (fits) remaining -= length;
    }
  }
  return {
    method, params, root, folders, opened, uri: doc.uri.toString(), text,
    version: doc.version, languageId: doc.languageId,
    schemas: Array.isArray(schemas) ? JSON.parse(JSON.stringify(schemas.slice(0, 128))) : [],
  };
}

// Schema regexes and deeply nested JSON must not block the extension host.
// One bounded worker serializes requests. Build snapshots only when dequeued.
function client(context) {
  const jobs = [];
  let current, worker, timer, disposed = false;
  function finish(message) {
    clearTimeout(timer);
    const job = current;
    current = undefined;
    job?.resolve(job.valid() ? message : undefined);
    pump();
  }
  function reset(instance) {
    if (worker !== instance) return;
    worker = undefined;
    void instance.terminate();
    finish();
  }
  function pump() {
    if (current || disposed) return;
    while (jobs.length) {
      current = jobs.shift();
      if (!current.valid()) {
        current.resolve();
        current = undefined;
        continue;
      }
      try {
        const data = current.snapshot();
        if (!data) return finish();
        if (!worker) {
          const instance = worker = new Worker(join(__dirname, 'service.mjs'), {
            resourceLimits: { maxOldGenerationSizeMb: 128 },
          });
          instance.on('message', result => { if (worker === instance) finish(result); });
          instance.on('error', () => reset(instance));
          instance.on('exit', () => reset(instance));
          instance.unref();
        }
        timer = setTimeout(reset, 3000, worker);
        worker.postMessage(data);
      } catch { finish(); }
      return;
    }
  }
  context.subscriptions.push({ dispose() {
    disposed = true;
    if (worker) reset(worker);
    for (const job of jobs.splice(0)) job.resolve();
  } });
  return function request(doc, method, params, token) {
    const version = doc.version;
    if (disposed || jobs.length >= 128) return Promise.resolve();
    return new Promise(resolve => {
      jobs.push({
        resolve, snapshot: () => snapshot(doc, method, params),
        valid: () => !doc.isClosed && doc.version === version && !token?.isCancellationRequested,
      });
      pump();
    });
  };
}

function validate(context, request) {
  const diagnostics = v.languages.createDiagnosticCollection('json');
  const dependencies = new Map(), timers = new Map();
  let schemaRevision = 0;
  function schedule(doc) {
    if (!supported(doc) || doc.isClosed) return;
    clearTimeout(timers.get(doc));
    const timer = setTimeout(async () => {
      const revision = schemaRevision;
      const response = config(doc).get('validate.enable', true) && await request(doc, 'validate');
      if (timers.get(doc) !== timer || doc.isClosed) return;
      // A schema can change during the first request, before we know which
      // files to watch. Recheck the snapshot before publishing diagnostics.
      if (revision !== schemaRevision && response?.dependencies.size) return schedule(doc);
      timers.delete(doc);
      dependencies.set(doc, response?.dependencies ?? new Set());
      diagnostics.set(doc.uri, (response?.result ?? []).map(item => {
        const d = new v.Diagnostic(range(item.range), item.message, (item.severity ?? 1) - 1);
        d.source = doc.languageId;
        d.code = item.code;
        return d;
      }));
    }, 100);
    timers.set(doc, timer);
  }
  function changed(uri) {
    if (uri.scheme !== 'file' || !/\.jsonc?$/i.test(uri.fsPath)) return;
    schemaRevision++;
    for (const [doc, files] of dependencies) if (files.has(uri.fsPath)) schedule(doc);
  }
  function update(doc) { changed(doc.uri); schedule(doc); }
  const watcher = v.workspace.createFileSystemWatcher('**/*.{json,jsonc}');
  context.subscriptions.push(
    diagnostics, watcher, watcher.onDidChange(changed), watcher.onDidCreate(changed), watcher.onDidDelete(changed),
    v.workspace.onDidOpenTextDocument(update),
    v.workspace.onDidChangeTextDocument(event => update(event.document)),
    v.workspace.onDidChangeConfiguration(event => {
      if (event.affectsConfiguration('json')) v.workspace.textDocuments.forEach(schedule);
    }),
    v.workspace.onDidCloseTextDocument(doc => {
      clearTimeout(timers.get(doc));
      timers.delete(doc);
      if (dependencies.delete(doc)) diagnostics.delete(doc.uri);
      changed(doc.uri);
    }),
    { dispose() { for (const timer of timers.values()) clearTimeout(timer); timers.clear(); } },
  );
  v.workspace.textDocuments.forEach(schedule);
}

function completion(data) {
  const item = new v.CompletionItem(data.label, v.CompletionItemKind[data.kind]);
  const text = data.textEdit?.newText ?? data.insertText ?? data.label;
  item.insertText = data.insertTextFormat === 2 ? new v.SnippetString(text) : text;
  if (data.textEdit?.range) item.range = range(data.textEdit.range);
  item.sortText = data.sortText;
  item.filterText = data.filterText;
  item.detail = data.detail;
  item.documentation = data.documentation?.kind === 'markdown'
    ? new v.MarkdownString(data.documentation.value) : data.documentation?.value ?? data.documentation;
  return item;
}
function symbol(item) {
  const result = new v.DocumentSymbol(item.name || '""', item.detail ?? '', item.kind - 1,
    range(item.range), range(item.selectionRange));
  result.children = item.children?.map(symbol) ?? [];
  return result;
}
function selection(item) {
  return new v.SelectionRange(range(item.range), item.parent && selection(item.parent));
}

exports.activate = context => {
  const request = client(context);
  validate(context, request);
  const query = async (...args) => (await request(...args))?.result;
  async function format(doc, selection, options, token) {
    const settings = config(doc);
    if (!settings.get('format.enable', true)) return;
    const edits = await query(doc, 'format', {
      range: selection && span(selection),
      options: { tabSize: options.tabSize, insertSpaces: options.insertSpaces, keepLines: settings.get('format.keepLines', false) },
    }, token);
    return edits?.map(edit);
  }
  context.subscriptions.push(
    v.languages.registerCompletionItemProvider(selector, {
      async provideCompletionItems(doc, pos, token) {
        const items = await query(doc, 'complete', { position: position(pos) }, token);
        return items?.map(completion);
      },
    }, '"', ':'),
    v.languages.registerHoverProvider(selector, {
      async provideHover(doc, pos, token) {
        const item = await query(doc, 'hover', { position: position(pos) }, token);
        if (item) return new v.Hover(item.contents, item.range && range(item.range));
      },
    }),
    v.languages.registerDocumentSymbolProvider(selector, {
      async provideDocumentSymbols(doc, token) {
        return (await query(doc, 'symbols', {}, token))?.map(symbol);
      },
    }),
    v.languages.registerDocumentFormattingEditProvider(selector, {
      provideDocumentFormattingEdits: (doc, options, token) => format(doc, undefined, options, token),
    }),
    v.languages.registerDocumentRangeFormattingEditProvider(selector, {
      provideDocumentRangeFormattingEdits: format,
    }),
    v.languages.registerFoldingRangeProvider(selector, {
      async provideFoldingRanges(doc, _context, token) {
        const items = await query(doc, 'fold', {}, token);
        return items?.map(item => new v.FoldingRange(item.startLine, item.endLine,
          item.kind === 'comment' ? v.FoldingRangeKind.Comment : item.kind === 'region' ? v.FoldingRangeKind.Region : undefined));
      },
    }),
    v.languages.registerSelectionRangeProvider(selector, {
      async provideSelectionRanges(doc, positions, token) {
        return (await query(doc, 'selection', { positions: positions.map(position) }, token))?.map(selection);
      },
    }),
    v.languages.registerColorProvider(selector, {
      async provideDocumentColors(doc, token) {
        const items = await query(doc, 'colors', {}, token);
        return items?.map(({ range: r, color: c }) => new v.ColorInformation(range(r), new v.Color(c.red, c.green, c.blue, c.alpha)));
      },
      async provideColorPresentations({ red, green, blue, alpha }, { document: doc, range: r }, token) {
        const items = await query(doc, 'presentations', { color: { red, green, blue, alpha }, range: span(r) }, token);
        return items?.map(data => {
          const item = new v.ColorPresentation(data.label);
          if (data.textEdit) item.textEdit = edit(data.textEdit);
          return item;
        });
      },
    }),
  );
};
