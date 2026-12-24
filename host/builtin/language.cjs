const { Worker } = require('node:worker_threads');

// Use the extension's own VS Code API instance. The workers only receive
// structured snapshots and never load an extension or a workspace module.
const position = ({ line, character }) => ({ line, character });
const span = range => ({ start: position(range.start), end: position(range.end) });

function snapshot(doc, method, params, options) {
  const text = doc.getText();
  if (text.length > 2 * 1024 * 1024) return;
  return {
    method, params, text, uri: doc.uri.toString(), version: doc.version, languageId: doc.languageId,
    ...options.snapshot(doc, method),
  };
}

// One bounded worker per extension serializes requests. Build snapshots
// when dequeued and discard responses for closed, changed or cancelled jobs.
function client(context, options) {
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
          const instance = worker = new Worker(options.workerPath, {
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
  async function once(doc, method, params, token, lasting) {
    const { version, languageId } = doc;
    if (disposed || jobs.length >= 128) return;
    const extra = await options.prepare?.(doc, method);
    if (disposed) return;
    const complete = data => data && { ...data, ...extra, loaded: options.loaded?.(doc) };
    return new Promise(resolve => {
      jobs.push({
        resolve, snapshot: () => complete(lasting || snapshot(doc, method, params, options)),
        valid: () => !doc.isClosed && (lasting || doc.version === version) && doc.languageId === languageId &&
          !token?.isCancellationRequested,
      });
      pump();
    });
  }
  // A worker never waits for the web. It says which addresses it wants, and
  // gets the job again when they are here.
  return async function request(doc, method, params, token) {
    // Suggestions still fit after another letter. They need the text from
    // before it, which their position belongs to.
    const lasting = method === 'complete' && snapshot(doc, method, params, options);
    for (let round = 0; ; round++) {
      const reply = await once(doc, method, params, token, lasting);
      if (!reply?.wanted?.size || !options.load || round === 64) return reply;
      await options.load(doc, reply.wanted);
      if (disposed || doc.isClosed || token?.isCancellationRequested) return;
    }
  };
}

function validate(v, context, options, request, range) {
  const { languages, watch } = options;
  const diagnostics = v.languages.createDiagnosticCollection(languages[0]);
  const dependencies = new Map(), timers = new Map();
  let dependencyRevision = 0;
  function schedule(doc) {
    // The other side of a comparison is not the text that is being written.
    if (doc.isClosed || doc.uri.scheme === 'git' || !languages.includes(doc.languageId)) return;
    clearTimeout(timers.get(doc));
    const timer = setTimeout(async () => {
      const revision = dependencyRevision;
      const response = options.validate(doc) && await request(doc, 'validate');
      if (timers.get(doc) !== timer || doc.isClosed) return;
      // A schema can change during the first request, before we know which
      // files to watch. Recheck the snapshot before publishing diagnostics.
      if (revision !== dependencyRevision && response?.dependencies.size) return schedule(doc);
      timers.delete(doc);
      dependencies.set(doc, response?.dependencies ?? new Set());
      const problems = (response?.result ?? []).map(item => {
        const d = new v.Diagnostic(range(item.range), item.message, (item.severity ?? 1) - 1);
        d.source = item.embeddedLanguage ?? doc.languageId;
        d.code = item.code;
        d.tags = item.tags;
        d.data = item.data;
        d.relatedInformation = item.relatedInformation?.map(({ location, message }) =>
          new v.DiagnosticRelatedInformation(new v.Location(v.Uri.parse(location.uri), range(location.range)), message));
        return d;
      });
      diagnostics.set(doc.uri, options.validated?.(doc, problems) ?? problems);
    }, 100);
    timers.set(doc, timer);
  }
  function changed(uri) {
    const file = uri.scheme === 'file';
    if (!watch || (file ? !watch.matches(uri.fsPath) : !watch.changed?.(uri))) return;
    const name = file ? uri.fsPath : uri.toString(true);
    dependencyRevision++;
    for (const [doc, files] of dependencies) if (files.has(name)) schedule(doc);
  }
  function update(doc) { changed(doc.uri); schedule(doc); }
  if (watch) {
    const watcher = v.workspace.createFileSystemWatcher(watch.glob);
    context.subscriptions.push(watcher, watcher.onDidChange(changed), watcher.onDidCreate(changed), watcher.onDidDelete(changed));
  }
  options.onDidChange?.(() => v.workspace.textDocuments.forEach(schedule), undefined, context.subscriptions);
  context.subscriptions.push(
    diagnostics,
    v.workspace.onDidOpenTextDocument(update),
    v.workspace.onDidChangeTextDocument(event => update(event.document)),
    v.workspace.onDidChangeConfiguration(event => {
      if ((options.validationSettings ?? languages).some(id => event.affectsConfiguration(id))) {
        v.workspace.textDocuments.forEach(schedule);
      }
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
  return () => v.workspace.textDocuments.forEach(schedule);
}

// CSS and HTML expose locations and workspace edits confined to the
// current document. Both workers return ranges in the original buffer.
function localFeatures(v, context, { selector, query, range, edit }) {
  function changes(doc, edits) {
    if (!edits?.length) return;
    const result = new v.WorkspaceEdit();
    result.set(doc.uri, edits.map(edit));
    return result;
  }
  context.subscriptions.push(
    v.languages.registerDefinitionProvider(selector, {
      async provideDefinition(doc, pos, token) {
        const result = await query(doc, 'definition', { position: position(pos) }, token);
        if (result) return new v.Location(doc.uri, range(result));
      },
    }),
    v.languages.registerReferenceProvider(selector, {
      async provideReferences(doc, pos, { includeDeclaration }, token) {
        const items = await query(doc, 'references', { position: position(pos), includeDeclaration }, token);
        return items?.map(item => new v.Location(doc.uri, range(item.range)));
      },
    }),
    v.languages.registerDocumentHighlightProvider(selector, {
      async provideDocumentHighlights(doc, pos, token) {
        const items = await query(doc, 'highlights', { position: position(pos) }, token);
        return items?.map(item => new v.DocumentHighlight(range(item.range), item.kind - 1));
      },
    }),
    v.languages.registerRenameProvider(selector, {
      async prepareRename(doc, pos, token) {
        const result = await query(doc, 'prepareRename', { position: position(pos) }, token);
        if (result) return range(result);
      },
      async provideRenameEdits(doc, pos, newName, token) {
        return changes(doc, await query(doc, 'rename', { position: position(pos), newName }, token));
      },
    }),
    v.languages.registerCodeActionsProvider(selector, {
      async provideCodeActions(doc, selection, context, token) {
        if (context.only && !context.only.contains(v.CodeActionKind.QuickFix)) return;
        const actions = await query(doc, 'actions', { range: span(selection) }, token);
        return actions?.map(({ title, edits }) => {
          const action = new v.CodeAction(title, v.CodeActionKind.QuickFix);
          action.edit = changes(doc, edits);
          return action;
        });
      },
    }, { providedCodeActionKinds: [v.CodeActionKind.QuickFix] }),
  );
}

module.exports = function registerLanguage(v, context, options) {
  const selector = options.languages.map(language => ({ language }));
  const range = ({ start, end }) => new v.Range(start.line, start.character, end.line, end.character);
  const edit = item => v.TextEdit.replace(range(item.range), item.newText);
  const request = client(context, options);
  const refresh = options.validate ? validate(v, context, options, request, range) : undefined;
  const query = async (...args) => (await request(...args))?.result;

  function completion(data) {
    const item = new v.CompletionItem(data.label, v.CompletionItemKind[data.kind]);
    const text = data.textEdit?.newText ?? data.insertText ?? data.label;
    item.insertText = data.insertTextFormat === 2 ? new v.SnippetString(text) : text;
    if (data.textEdit?.range) item.range = range(data.textEdit.range);
    if (data.suggest) item.command = { command: 'editor.action.triggerSuggest', title: 'Suggest' };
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

  async function format(doc, selected, formatting, token) {
    const extras = options.format(doc);
    if (!extras) return;
    const edits = await query(doc, 'format', {
      range: selected && span(selected),
      options: { ...extras, tabSize: formatting.tabSize, insertSpaces: formatting.insertSpaces },
    }, token);
    return edits?.map(edit);
  }
  context.subscriptions.push(
    v.languages.registerCompletionItemProvider(selector, {
      async provideCompletionItems(doc, pos, token) {
        const items = await query(doc, 'complete', { position: position(pos) }, token);
        return items?.map(completion);
      },
    }, ...options.triggers),
    v.languages.registerHoverProvider(selector, {
      async provideHover(doc, pos, token) {
        const item = await query(doc, 'hover', { position: position(pos) }, token);
        if (!item) return;
        const contents = item.contents?.kind === 'markdown'
          ? new v.MarkdownString(item.contents.value) : item.contents;
        return new v.Hover(contents, item.range && range(item.range));
      },
    }),
    v.languages.registerDocumentSymbolProvider(selector, {
      async provideDocumentSymbols(doc, token) {
        const items = await query(doc, 'symbols', {}, token);
        if (items) options.outlined?.(doc, items);
        return items?.map(symbol);
      },
    }),
  );
  if (options.links) context.subscriptions.push(
    v.languages.registerDocumentLinkProvider(selector, {
      async provideDocumentLinks(doc, token) {
        const items = await query(doc, 'links', {}, token);
        return items?.map(item => new v.DocumentLink(range(item.range), item.target && v.Uri.parse(item.target)));
      },
    }),
  );
  if (options.format) context.subscriptions.push(
    v.languages.registerDocumentFormattingEditProvider(selector, {
      provideDocumentFormattingEdits: (doc, options, token) => format(doc, undefined, options, token),
    }),
    v.languages.registerDocumentRangeFormattingEditProvider(selector, {
      provideDocumentRangeFormattingEdits: format,
    }),
  );
  context.subscriptions.push(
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
  );
  if (options.colors !== false) context.subscriptions.push(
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
  const adapter = { selector, query, range, position, edit, refresh };
  if (options.localFeatures) localFeatures(v, context, adapter);
  return adapter;
};
