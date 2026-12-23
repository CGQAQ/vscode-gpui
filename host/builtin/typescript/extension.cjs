// The bundled compiler runs in-process. Never resolve a workspace SDK, load
// tsserver plugins, run build tools or emit JavaScript into the project.
const ts = require('typescript');
const v = require('vscode');
const fs = require('node:fs');
const path = require('node:path');

const kinds = new Map([
  ['typescript', ts.ScriptKind.TS], ['typescriptreact', ts.ScriptKind.TSX],
  ['javascript', ts.ScriptKind.JS], ['javascriptreact', ts.ScriptKind.JSX],
]);
const selector = [...kinds.keys()].map(language => ({ language, scheme: 'file' }));
const supported = doc => doc.uri.scheme === 'file' && kinds.has(doc.languageId);
const sourceExtensions = ['.ts', '.tsx', '.mts', '.cts', '.js', '.jsx', '.mjs', '.cjs'];
const ignoredDirectories = ['**/node_modules/**', '**/.git/**', '**/dist/**', '**/out/**', '**/build/**'];
const display = parts => ts.displayPartsToString(parts);
const spanRange = (doc, span) => new v.Range(doc.positionAt(span.start), doc.positionAt(span.start + span.length));
const preferences = {
  allowRenameOfImportPath: false, includeCompletionsForModuleExports: true,
  includeCompletionsWithInsertText: true, includePackageJsonAutoImports: 'off',
};

function inside(root, file) {
  const rel = path.relative(root, file);
  return !path.isAbsolute(rel) && rel !== '..' && !rel.startsWith('..' + path.sep);
}

const folderOf = uri => v.workspace.getWorkspaceFolder(uri)?.uri.fsPath;
// TypeScript also asks for open buffers using forward slashes on Windows.
const fileKey = file => process.platform === 'win32' ? v.Uri.file(file).fsPath : file;

function project(root, diagnostics) {
  const lib = path.dirname(ts.getDefaultLibFilePath({}));
  const open = new Map();
  let revision = 0, service, timer, options, roots = [], reload = false, configuredProject = false;

  // A nested workspace folder owns its own project, even when the outer
  // tsconfig includes **/*.ts. Check both lexical and resolved paths to keep
  // symlinks from bringing in another folder's sources.
  const owns = file => inside(root, file) && folderOf(v.Uri.file(file)) === root;
  const bundled = file => inside(lib, file);
  function disk(file, directory = false) {
    try {
      const allowed = bundled(file) ? bundled : owns;
      if (!allowed(file) || !allowed(fs.realpathSync.native(file))) return;
      const stat = fs.statSync(file);
      if (directory ? stat.isDirectory() : stat.isFile() && stat.size <= 16 * 1024 * 1024) return stat;
    } catch { /* Unresolved imports have many speculative lookup paths. */ }
  }
  function readFile(file) {
    const doc = open.get(fileKey(file));
    if (doc) return doc.getText();
    if (disk(file)) return ts.sys.readFile(file);
  }

  const host = {
    getCompilationSettings: () => options,
    getCurrentDirectory: () => root,
    getDefaultLibFileName: ts.getDefaultLibFilePath,
    useCaseSensitiveFileNames: () => ts.sys.useCaseSensitiveFileNames,
    getProjectVersion: () => String(revision),
    getScriptFileNames: () => [...new Set([...open.keys(), ...roots])],
    getScriptKind: file => kinds.get(open.get(fileKey(file))?.languageId) ?? ts.getScriptKindFromFileName(file),
    getScriptVersion(file) {
      const doc = open.get(fileKey(file));
      if (doc) return doc.languageId + ':' + doc.version;
      const stat = disk(file);
      return stat ? stat.mtimeMs + ':' + stat.size : '';
    },
    getScriptSnapshot(file) {
      const text = readFile(file);
      if (text !== undefined) return ts.ScriptSnapshot.fromString(text);
    },
    fileExists: file => open.has(fileKey(file)) || !!disk(file),
    directoryExists: dir => !!disk(dir, true),
    getDirectories: dir => disk(dir, true)
      ? ts.sys.getDirectories(dir).filter(name => disk(path.join(dir, name), true)) : [],
    readFile,
  };

  // Let TypeScript apply tsconfig include/exclude rules, but bound discovery
  // before it traverses a monorepo. Direct imports still resolve separately.
  function readDirectory(dir, extensions, excludes, includes, depth) {
    let budget = 5000;
    return ts.matchFiles(dir, extensions, excludes, includes, ts.sys.useCaseSensitiveFileNames, root,
      Math.min(depth ?? 20, 20), folder => {
        const files = [], directories = [];
        if (budget > 0 && disk(folder, true)) {
          try {
            for (const entry of fs.readdirSync(folder, { withFileTypes: true })) {
              if (--budget < 0) break;
              if (entry.isFile()) files.push(entry.name);
              if (entry.isDirectory() && !['.git', 'node_modules'].includes(entry.name)) directories.push(entry.name);
            }
          } catch { /* Directory was removed or cannot be read. */ }
        }
        return { files, directories };
      }, file => file);
  }

  function projectFiles(files) {
    const names = [];
    let bytes = 0;
    for (const file of files) {
      const stat = disk(file);
      if (!stat || !owns(file)) continue;
      bytes += stat.size;
      if (names.length === 512 || bytes > 16 * 1024 * 1024) break;
      names.push(file);
    }
    return names;
  }

  function configure() {
    configuredProject = false;
    let configured = {};
    roots = [];
    for (const file of ['tsconfig.json', 'jsconfig.json']) {
      const target = path.join(root, file);
      const text = readFile(target);
      if (text === undefined) continue;
      configuredProject = true;
      const { config } = ts.parseConfigFileTextToJson(target, text);
      if (config && typeof config === 'object' && !Array.isArray(config)) {
        const parsed = ts.parseJsonConfigFileContent(config, {
          ...host, readDirectory, useCaseSensitiveFileNames: ts.sys.useCaseSensitiveFileNames,
        }, root, {}, target);
        configured = parsed.options;
        roots = projectFiles(parsed.fileNames);
      }
      break;
    }
    options = {
      target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext, moduleResolution: ts.ModuleResolutionKind.Bundler,
      jsx: ts.JsxEmit.Preserve, skipLibCheck: true, allowImportingTsExtensions: true,
      ...configured, noEmit: true, allowJs: true, allowNonTsExtensions: true, plugins: [],
    };
    service?.dispose();
    service = ts.createLanguageService(host);
    reload = false;
  }

  function check() {
    if (reload) configure();
    const changes = [];
    for (const [file, doc] of open) {
      const issues = service.getSyntacticDiagnostics(file);
      const results = issues.length ? issues : service.getSemanticDiagnostics(file);
      // The editor fades unused code and strikes out what is outdated.
      const quiet = issues.length ? [] : service.getSuggestionDiagnostics(file)
        .filter(issue => issue.reportsUnnecessary || issue.reportsDeprecated);
      changes.push([doc.uri, [...results.slice(0, 500), ...quiet.slice(0, 500)].map(issue => {
        const range = spanRange(doc, { start: issue.start ?? 0, length: issue.length ?? 0 });
        const message = ts.flattenDiagnosticMessageText(issue.messageText, '\n');
        const { Error, Suggestion } = ts.DiagnosticCategory;
        const severity = issue.category === Error ? v.DiagnosticSeverity.Error
          : issue.category === Suggestion ? v.DiagnosticSeverity.Hint : v.DiagnosticSeverity.Warning;
        const diagnostic = new v.Diagnostic(range, message, severity);
        diagnostic.tags = [
          ...issue.reportsUnnecessary ? [v.DiagnosticTag.Unnecessary] : [],
          ...issue.reportsDeprecated ? [v.DiagnosticTag.Deprecated] : [],
        ];
        diagnostic.source = 'ts';
        diagnostic.code = issue.code;
        return diagnostic;
      })]);
    }
    diagnostics.set(changes);
  }

  function refresh() {
    revision++;
    clearTimeout(timer);
    timer = setTimeout(() => {
      try { check(); }
      catch (error) { console.warn('TypeScript diagnostics failed', error); }
    }, 250);
  }
  function update(doc) {
    open.set(doc.uri.fsPath, doc);
    refresh();
  }
  function close(doc) {
    if (open.delete(doc.uri.fsPath)) {
      diagnostics.delete(doc.uri);
      if (open.size) refresh();
    }
    return !open.size;
  }
  function changed(uri, structure = false) {
    if (open.has(uri.fsPath)) return;
    if (structure || uri.fsPath.endsWith('.json')) reload = true;
    refresh();
  }

  configure();
  function location({ fileName, textSpan }) {
    const source = service.getProgram().getSourceFile(fileName);
    if (!source) return;
    const at = offset => {
      const { line, character } = source.getLineAndCharacterOfPosition(offset);
      return new v.Position(line, character);
    };
    return new v.Location(v.Uri.file(fileName), new v.Range(at(textSpan.start), at(textSpan.start + textSpan.length)));
  }
  function editsForMove(from, to) {
    if (!owns(from) || !owns(to) || [from, to].some(file => path.relative(root, file).split(path.sep).includes('node_modules'))) return [];
    const source = disk(from, true) ? readDirectory(from, sourceExtensions, ignoredDirectories, ['**/*'])[0] : from;
    if (!source || !sourceExtensions.includes(path.extname(source).toLowerCase())) return [];
    const language = /\.[cm]?jsx?$/i.test(source) ? 'javascript' : 'typescript';
    if (v.workspace.getConfiguration(language, v.Uri.file(source)).get('updateImportsOnFileMove.enabled') === 'never') return [];
    if (reload) configure();
    // Unconfigured projects normally contain only open files and their
    // dependencies. Include unopened importers only for this refactoring.
    const previous = roots;
    if (!configuredProject) {
      roots = projectFiles(readDirectory(root, sourceExtensions, ignoredDirectories, ['**/*']));
      revision++;
    }
    try {
      const changes = service.getEditsForFileRename(ts.normalizePath(from), ts.normalizePath(to), {}, preferences);
      const result = [];
      for (const change of changes) {
        if (change.isNewFile || !canRename(change.fileName)) return;
        for (const { span, newText } of change.textChanges) {
          const target = location({ fileName: change.fileName, textSpan: span });
          if (!target) return;
          result.push({ uri: target.uri, range: target.range, newText });
        }
      }
      return result;
    } finally {
      if (previous !== roots) { roots = previous; revision++; }
    }
  }
  function canRename(file) {
    if (!owns(file) || path.relative(root, file).split(path.sep).includes('node_modules')) return false;
    // A closed importer may have changed before the file watcher ran.
    // Never apply offsets derived from a stale compiler snapshot.
    const source = service.getProgram().getSourceFile(file);
    return source && source.text === readFile(file);
  }
  return {
    get service() {
      if (reload) configure();
      return service;
    },
    location, update, close, changed,
    dispose() { clearTimeout(timer); service.dispose(); },
    canRename, editsForMove,
  };
}

// Create a compiler only when a folder has an open JS/TS document. Loose
// documents get their own in-memory project without access to adjacent files.
function projects(context) {
  const states = new Map();
  const diagnostics = v.languages.createDiagnosticCollection('typescript');
  function forDocument(doc) {
    const folder = folderOf(doc.uri);
    const key = folder ?? doc.uri.fsPath;
    let state = states.get(key);
    if (!state) {
      state = project(folder ?? path.dirname(doc.uri.fsPath), diagnostics);
      states.set(key, state);
    }
    return state;
  }
  function update(doc) {
    if (supported(doc)) forDocument(doc).update(doc);
  }
  function close(doc) {
    const key = folderOf(doc.uri) ?? doc.uri.fsPath;
    const state = states.get(key);
    if (state?.close(doc)) {
      state.dispose();
      states.delete(key);
    }
  }
  const changed = (uri, structure) => states.get(folderOf(uri))?.changed(uri, structure);
  function updateImports(files) {
    const edit = new v.WorkspaceEdit();
    const seen = new Map();
    for (const { oldUri, newUri } of files) {
      if (oldUri.scheme !== 'file' || newUri.scheme !== 'file') continue;
      const root = folderOf(oldUri);
      const state = root && states.get(root);
      if (!state || folderOf(newUri) !== root) continue;
      const changes = state.editsForMove(oldUri.fsPath, newUri.fsPath);
      if (!changes) return;
      for (const { uri, range, newText } of changes) {
        const key = JSON.stringify([uri.toString(), range.start.line, range.start.character, range.end.line, range.end.character]);
        if (seen.has(key)) {
          if (seen.get(key) !== newText) return;
          continue;
        }
        seen.set(key, newText);
        edit.replace(uri, range, newText);
      }
    }
    if (seen.size) return edit;
  }
  const watcher = v.workspace.createFileSystemWatcher('**/*.{js,mjs,cjs,jsx,ts,mts,cts,tsx,json}');
  context.subscriptions.push(
    v.workspace.onWillRenameFiles(event => event.waitUntil(Promise.resolve().then(() => updateImports(event.files)))),
    v.workspace.onDidRenameFiles(({ files }) => {
      for (const { oldUri, newUri } of files) { changed(oldUri, true); changed(newUri, true); }
    }),
    diagnostics, watcher, watcher.onDidCreate(uri => changed(uri, true)),
    watcher.onDidDelete(uri => changed(uri, true)), watcher.onDidChange(changed),
    v.workspace.onDidOpenTextDocument(update), v.workspace.onDidCloseTextDocument(close),
    v.workspace.onDidChangeTextDocument(event => update(event.document)),
    { dispose() { for (const state of states.values()) state.dispose(); } },
  );
  for (const doc of v.workspace.textDocuments) update(doc);
  return forDocument;
}

const K = v.CompletionItemKind;
const completionKind = new Map(Object.entries({
  'class': K.Class, 'local class': K.Class, interface: K.Interface, type: K.TypeParameter,
  function: K.Function, 'local function': K.Function, method: K.Method, constructor: K.Constructor,
  keyword: K.Keyword, property: K.Property, getter: K.Property, setter: K.Property, const: K.Constant,
  enum: K.Enum, 'enum member': K.EnumMember, module: K.Module, directory: K.Folder, script: K.File,
}));

// Compiler actions may carry package installation commands or create other
// files. Only expose plain, current-document edits for these automatic paths.
function textEdits(doc, changes) {
  if (changes.some(change => fileKey(change.fileName) !== doc.uri.fsPath || change.isNewFile)) return [];
  return changes.flatMap(change => change.textChanges.map(({ span, newText }) =>
    v.TextEdit.replace(spanRange(doc, span), newText)));
}

function codeActions(projectState, doc, _range, context) {
  const service = projectState.service;
  const file = doc.uri.fsPath;
  const actions = [];
  function add(title, kind, changes) {
    const edits = textEdits(doc, changes);
    if (!edits.length) return;
    const action = new v.CodeAction(title, kind);
    action.edit = new v.WorkspaceEdit();
    action.edit.set(doc.uri, edits);
    actions.push(action);
  }
  const organize = v.CodeActionKind.SourceOrganizeImports;
  if (context.only?.contains(organize)) {
    add('Organize Imports', organize, service.organizeImports({ type: 'file', fileName: file }, {}, preferences));
  }
  if (!context.only || context.only.contains(v.CodeActionKind.QuickFix)) {
    for (const diag of context.diagnostics.slice(0, 20)) {
      if (diag.source !== 'ts' || !Number.isInteger(diag.code)) continue;
      const fixes = service.getCodeFixesAtPosition(file, doc.offsetAt(diag.range.start), doc.offsetAt(diag.range.end),
        [diag.code], {}, preferences);
      for (const fix of fixes) {
        if (!fix.commands?.length) add(fix.description, v.CodeActionKind.QuickFix, fix.changes);
      }
    }
  }
  return actions;
}

exports.activate = context => {
  const forDocument = projects(context);
  const imports = new WeakMap();
  const query = (method, doc, pos, ...args) =>
    forDocument(doc).service[method](doc.uri.fsPath, doc.offsetAt(pos), ...args);
  const locations = (method, doc, pos) =>
    (query(method, doc, pos) ?? []).map(forDocument(doc).location).filter(Boolean);
  context.subscriptions.push(
    v.languages.registerCompletionItemProvider(selector, {
      provideCompletionItems(doc, pos) {
        const data = query('getCompletionsAtPosition', doc, pos, preferences);
        if (!data) return;
        const word = doc.getWordRangeAtPosition(pos, /[$_\p{ID_Start}][$\p{ID_Continue}]*/u);
        return data.entries.filter(entry => entry.kind !== 'warning').map(entry => {
          const item = new v.CompletionItem(entry.name, completionKind.get(entry.kind) ?? K.Variable);
          item.detail = entry.sourceDisplay ? display(entry.sourceDisplay) : entry.kind;
          if (entry.hasAction) imports.set(item, { doc, pos, version: doc.version, entry });
          item.sortText = entry.sortText + entry.name;
          item.insertText = entry.insertText || entry.name;
          const span = entry.replacementSpan ?? data.optionalReplacementSpan;
          const range = span ? spanRange(doc, span) : word;
          if (range?.contains(pos) && range.isSingleLine) {
            const end = word && word.start.isEqual(range.start) && word.end.isAfter(range.end) ? word.end : range.end;
            item.range = { inserting: new v.Range(range.start, pos), replacing: new v.Range(range.start, end) };
          }
          return item;
        });
      },
      resolveCompletionItem(item) {
        const state = imports.get(item);
        if (!state || state.doc.isClosed || state.doc.version !== state.version) return item;
        const { doc, pos, entry } = state;
        const info = query('getCompletionEntryDetails', doc, pos, entry.name, {}, entry.source, preferences, entry.data);
        if (info?.codeActions?.length && info.codeActions.every(action => !action.commands?.length)) {
          item.additionalTextEdits = textEdits(doc, info.codeActions.flatMap(action => action.changes));
        }
        return item;
      },
    }, '.', '"', "'", '/'),
    v.languages.registerCodeActionsProvider(selector, {
      provideCodeActions: (doc, range, ctx) => codeActions(forDocument(doc), doc, range, ctx),
    }, { providedCodeActionKinds: [v.CodeActionKind.QuickFix, v.CodeActionKind.SourceOrganizeImports] }),
    v.languages.registerHoverProvider(selector, {
      provideHover(doc, pos) {
        const info = query('getQuickInfoAtPosition', doc, pos);
        if (!info) return;
        const markdown = new v.MarkdownString().appendCodeblock(display(info.displayParts), doc.languageId);
        if (info.documentation?.length) {
          const documentation = new v.MarkdownString().appendText(display(info.documentation));
          markdown.appendMarkdown('\n' + documentation.value.replaceAll('&nbsp;', ' '));
        }
        return new v.Hover(markdown, spanRange(doc, info.textSpan));
      },
    }),
    v.languages.registerSignatureHelpProvider(selector, {
      provideSignatureHelp(doc, pos) {
        const info = query('getSignatureHelpItems', doc, pos, undefined);
        if (!info) return;
        const result = new v.SignatureHelp();
        result.activeSignature = info.selectedItemIndex;
        result.activeParameter = info.argumentIndex;
        result.signatures = info.items.map(item => {
          let label = display(item.prefixDisplayParts);
          const params = item.parameters.map((param, index) => {
            if (index) label += display(item.separatorDisplayParts);
            const start = label.length;
            label += display(param.displayParts);
            return new v.ParameterInformation([start, label.length], display(param.documentation));
          });
          const signature = new v.SignatureInformation(label + display(item.suffixDisplayParts), display(item.documentation));
          signature.parameters = params;
          return signature;
        });
        return result;
      },
    }, '(', ',', '<'),
    v.languages.registerDefinitionProvider(selector, {
      provideDefinition: (doc, pos) => locations('getDefinitionAtPosition', doc, pos),
    }),
    v.languages.registerTypeDefinitionProvider(selector, {
      provideTypeDefinition: (doc, pos) => locations('getTypeDefinitionAtPosition', doc, pos),
    }),
    v.languages.registerImplementationProvider(selector, {
      provideImplementation: (doc, pos) => locations('getImplementationAtPosition', doc, pos),
    }),
    v.languages.registerReferenceProvider(selector, {
      provideReferences(doc, pos, options) {
        const groups = query('findReferences', doc, pos) ?? [];
        return groups.flatMap(group => group.references)
          .filter(ref => options.includeDeclaration || !ref.isDefinition).map(forDocument(doc).location).filter(Boolean);
      },
    }),
    v.languages.registerLinkedEditingRangeProvider(selector, {
      provideLinkedEditingRanges(doc, pos) {
        const found = query('getLinkedEditingRangeAtPosition', doc, pos);
        if (!found) return;
        const word = found.wordPattern && new RegExp(found.wordPattern);
        return new v.LinkedEditingRanges(found.ranges.map(span => spanRange(doc, span)), word);
      },
    }),
    v.languages.registerRenameProvider(selector, {
      prepareRename(doc, pos) {
        const info = query('getRenameInfo', doc, pos, preferences);
        if (!info.canRename) throw new Error(info.localizedErrorMessage);
        return spanRange(doc, info.triggerSpan);
      },
      provideRenameEdits(doc, pos, name) {
        if (!ts.isIdentifierText(name, ts.ScriptTarget.Latest)) throw new Error('Enter a valid identifier.');
        const projectState = forDocument(doc);
        const edits = new v.WorkspaceEdit();
        const refs = query('findRenameLocations', doc, pos, false, false, preferences);
        if (!refs?.length) return;
        for (const file of new Set(refs.map(ref => ref.fileName))) {
          if (!projectState.canRename(file)) throw new Error('Cannot rename in changed files or external dependencies.');
        }
        for (const ref of refs) {
          const target = projectState.location(ref);
          if (!target) throw new Error('Cannot resolve the rename target.');
          edits.replace(target.uri, target.range, (ref.prefixText ?? '') + name + (ref.suffixText ?? ''));
        }
        return edits;
      },
    }),
  );
};
