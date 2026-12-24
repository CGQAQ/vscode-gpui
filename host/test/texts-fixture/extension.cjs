// A small language for texts that need not be files, and the file system
// `memo:` with two of them. `let` declares a name and `bad` is a mistake.
const v = require('vscode');
const { languages, window, workspace } = v;

const files = new Map([
  ['/one.notes', 'let one\nuse two\nbad  word\nsee memo:/two.notes\n'],
  ['/two.notes', 'let two\nuse one\n'],
]);
const changes = new v.EventEmitter();
const fileSystem = {
  onDidChangeFile: changes.event,
  watch: () => ({ dispose() {} }),
  stat(uri) {
    if (!files.has(uri.path)) throw v.FileSystemError.FileNotFound(uri);
    return { type: v.FileType.File, ctime: 0, mtime: 0, size: Buffer.byteLength(files.get(uri.path)) };
  },
  readDirectory: () => [...files.keys()].map(path => [path.slice(1), v.FileType.File]),
  readFile(uri) {
    if (!files.has(uri.path)) throw v.FileSystemError.FileNotFound(uri);
    return Buffer.from(files.get(uri.path));
  },
  writeFile(uri, content) { files.set(uri.path, Buffer.from(content).toString()); },
  createDirectory() {}, delete() {}, rename() {},
};

function* words(doc, pattern) {
  const text = doc.getText();
  for (const match of text.matchAll(pattern)) {
    const start = match.index + match[0].length - match.at(-1).length;
    yield { name: match.at(-1), range: new v.Range(doc.positionAt(start), doc.positionAt(start + match.at(-1).length)) };
  }
}
const wordAt = (doc, pos) => {
  const range = doc.getWordRangeAtPosition(pos);
  return range && doc.getText(range);
};
const names = doc => [...words(doc, /\blet (\w+)/g)];
const uses = (doc, name) => [...words(doc, new RegExp('\\b(' + name + ')\\b', 'g'))].map(word => word.range);
const mistakes = doc => [...words(doc, /\b(bad)\b/g)].map(word => word.range);
// The open texts of the same file system, and those that are not open.
async function family(doc) {
  const open = workspace.textDocuments.filter(other => other.languageId === 'notes' && other.uri.scheme === doc.uri.scheme);
  if (doc.uri.scheme !== 'memo') return open;
  return Promise.all([...files.keys()].map(path => workspace.openTextDocument(v.Uri.from({ scheme: 'memo', path }))));
}
async function places(doc, pos, list) {
  const name = wordAt(doc, pos);
  const found = [];
  for (const other of name ? await family(doc) : []) {
    for (const range of list(other, name)) found.push(new v.Location(other.uri, range));
  }
  return found;
}

exports.activate = context => {
  const selector = { language: 'notes' };
  const problems = languages.createDiagnosticCollection('notes');
  const legend = new v.SemanticTokensLegend(['variable'], ['declaration']);
  const check = doc => {
    if (doc.languageId !== 'notes') return problems.delete(doc.uri);
    problems.set(doc.uri, mistakes(doc).map(range => new v.Diagnostic(range, 'This word is bad', v.DiagnosticSeverity.Warning)));
  };
  const item = (label, extra) => Object.assign(new v.CompletionItem(label, v.CompletionItemKind.Value), extra);
  context.subscriptions.push(
    problems,
    workspace.registerFileSystemProvider('memo', fileSystem),
    workspace.onDidOpenTextDocument(check), workspace.onDidChangeTextDocument(event => check(event.document)),
    workspace.onDidCloseTextDocument(doc => problems.delete(doc.uri)),
    languages.registerHoverProvider(selector, {
      provideHover: (doc, pos) => wordAt(doc, pos) && new v.Hover('The word **' + wordAt(doc, pos) + '** in ' + doc.uri.scheme),
    }),
    languages.registerCompletionItemProvider(selector, {
      provideCompletionItems: doc => [
        item('alphabet', { detail: doc.uri.scheme }), item('algebra', { insertText: new v.SnippetString('algebra(${1:x}) $0') }),
      ],
    }, '.'),
    languages.registerSignatureHelpProvider(selector, {
      provideSignatureHelp: doc => Object.assign(new v.SignatureHelp(), {
        signatures: [new v.SignatureInformation('algebra(x) in ' + doc.uri.scheme)], activeSignature: 0, activeParameter: 0,
      }),
    }, '('),
    languages.registerDefinitionProvider(selector, {
      provideDefinition: (doc, pos) => places(doc, pos, (other, name) => names(other).filter(word => word.name === name).map(word => word.range)),
    }),
    languages.registerReferenceProvider(selector, { provideReferences: (doc, pos) => places(doc, pos, uses) }),
    languages.registerDocumentHighlightProvider(selector, {
      provideDocumentHighlights: (doc, pos) => uses(doc, wordAt(doc, pos) ?? '-').map(range => new v.DocumentHighlight(range)),
    }),
    languages.registerRenameProvider(selector, {
      async provideRenameEdits(doc, pos, name) {
        const edit = new v.WorkspaceEdit();
        for (const { uri, range } of await places(doc, pos, uses)) edit.replace(uri, range, name);
        return edit;
      },
    }),
    languages.registerCodeActionsProvider(selector, {
      provideCodeActions: (doc, _range, { diagnostics }) => diagnostics.map(problem => {
        const action = new v.CodeAction('Make it good', v.CodeActionKind.QuickFix);
        action.edit = new v.WorkspaceEdit();
        action.edit.replace(doc.uri, problem.range, 'good');
        action.diagnostics = [problem];
        return action;
      }),
    }, { providedCodeActionKinds: [v.CodeActionKind.QuickFix] }),
    languages.registerDocumentFormattingEditProvider(selector, {
      provideDocumentFormattingEdits: doc => [...words(doc, /( {2,})/g)].map(word => v.TextEdit.replace(word.range, ' ')),
    }),
    languages.registerDocumentSemanticTokensProvider(selector, {
      provideDocumentSemanticTokens(doc) {
        const builder = new v.SemanticTokensBuilder(legend);
        for (const { range } of names(doc)) builder.push(range, 'variable', ['declaration']);
        return builder.build();
      },
    }, legend),
    languages.registerInlayHintsProvider(selector, {
      provideInlayHints: doc => names(doc).map(({ range }) => new v.InlayHint(range.end, ': note', v.InlayHintKind.Type)),
    }),
    languages.registerDocumentLinkProvider(selector, {
      provideDocumentLinks: doc => [...words(doc, /(memo:\S+)/g)].map(word => new v.DocumentLink(word.range, v.Uri.parse(word.name))),
    }),
    languages.registerCodeLensProvider(selector, {
      provideCodeLenses: doc => names(doc).map(({ name, range }) =>
        new v.CodeLens(range, { title: uses(doc, name).length + ' in ' + doc.uri.scheme, command: 'texts.info' })),
    }),
    languages.registerDocumentSymbolProvider(selector, {
      provideDocumentSymbols: doc => names(doc).map(({ name, range }) =>
        new v.DocumentSymbol(name, '', v.SymbolKind.Variable, range, range)),
    }),
    v.commands.registerCommand('texts.open', path =>
      workspace.openTextDocument(v.Uri.from({ scheme: 'memo', path: path ?? '/one.notes' })).then(doc => window.showTextDocument(doc))),
    v.commands.registerCommand('texts.info', () => window.showInformationMessage(JSON.stringify(workspace.textDocuments.map(doc =>
      ({ uri: doc.uri.toString(), language: doc.languageId, text: doc.getText(), dirty: doc.isDirty, untitled: doc.isUntitled }))))),
    v.commands.registerCommand('texts.run', async (name, ...args) => {
      try { window.showInformationMessage(JSON.stringify(await run[name](...args) ?? null)); }
      catch (error) { window.showErrorMessage(String(error)); }
    }),
  );
  const editor = () => window.activeTextEditor;
  const mark = window.createTextEditorDecorationType({ backgroundColor: '#7a3e9d' });
  const run = {
    mark: () => editor().setDecorations(mark, [new v.Range(0, 0, 0, 3)]),
    insert: text => editor().edit(edit => edit.insert(new v.Position(0, 0), text)),
    snippet: text => editor().insertSnippet(new v.SnippetString(text), new v.Position(0, 0)),
    save: () => editor().document.save(),
    language: async id => (await languages.setTextDocumentLanguage(editor().document, id)).languageId,
    show: async uri => (await window.showTextDocument(await workspace.openTextDocument(v.Uri.parse(uri)))).document.uri.toString(),
    hovers: async uri => (await v.commands.executeCommand('vscode.executeHoverProvider', v.Uri.parse(uri), new v.Position(0, 5)))
      .map(hover => hover.contents[0].value),
    active: () => editor()?.document.uri.toString(),
    tab() {
      const { input, isDirty } = window.tabGroups.activeTabGroup.activeTab;
      return { modified: input.modified.toString(), dirty: isDirty };
    },
    hide: () => editor().hide(),
    visible: () => window.visibleTextEditors.map(({ document, viewColumn }) => [document.uri.toString(), viewColumn ?? null]),
    replace(uri, text) {
      const edit = new v.WorkspaceEdit();
      edit.insert(v.Uri.parse(uri), new v.Position(0, 0), text);
      return workspace.applyEdit(edit);
    },
  };
  workspace.textDocuments.forEach(check);
};
