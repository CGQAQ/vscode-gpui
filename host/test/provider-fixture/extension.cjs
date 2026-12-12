const v = require('vscode');
const { languages, commands, window, workspace, Range, Position, CodeActionKind: Kind } = v;
const run = (id, ...args) => commands.executeCommand('vscode.' + id, ...args);
const report = value => window.showInformationMessage(JSON.stringify(value));
const selection = new v.Selection(0, 3, 0, 0);
const range = new Range(0, 0, 0, 3);
const symbol = new v.Location(v.Uri.parse('test-data:/symbol.js'), range);
const selector = { language: 'javascript', scheme: 'file' };
const opaque = { getValue() { return 42; } };
const command = { command: 'test.opaque', title: 'Opaque', arguments: [opaque] };
const wait = async (token, name) => {
  await new Promise(resolve => {
    token.onCancellationRequested(resolve);
    report('pending ' + name);
  });
  report('cancelled ' + name);
};
function replace(doc, value) {
  const edit = new v.WorkspaceEdit();
  edit.replace(doc.uri, range, value);
  return edit;
}

exports.activate = context => {
  let mode, seen, resolved, runs = 0;
  const diagnostics = languages.createDiagnosticCollection('providers');
  const problem = new v.Diagnostic(range, 'example');
  const actions = new WeakSet();
  const action = (title, kind) => {
    const item = new v.CodeAction(title, kind);
    actions.add(item);
    return item;
  };
  context.subscriptions.push(
    diagnostics,
    commands.registerCommand('test.opaque', item => { runs++; return item === opaque; }),
    workspace.registerTextDocumentContentProvider('test-data', { provideTextDocumentContent: () => 'var value = 1;\r\n' }),
    languages.registerCodeActionsProvider(selector, {
      provideCodeActions(doc, selected, options) {
        seen.push([doc.uri.fsPath, selected instanceof v.Selection && selected.isReversed,
          selected.start.character, selected.end.character, options.only?.value,
          options.triggerKind === v.CodeActionTriggerKind.Invoke, options.diagnostics[0] === problem]);
        const unavailable = action('Unavailable', Kind.QuickFix);
        unavailable.disabled = { reason: 'Blocked' };
        const other = action('Other', Kind.QuickFix.append('specific'));
        const preferred = action('Preferred', Kind.QuickFix);
        preferred.isPreferred = true;
        const best = action('Problem', Kind.QuickFix);
        best.diagnostics = [problem];
        return [unavailable, other, preferred, best, command];
      },
      async resolveCodeAction(item, token) {
        if (!actions.has(item)) throw new Error('Resolver lost original action');
        if (mode === 'wait') await wait(token, 'action');
        resolved.push(item.title);
        item.edit = replace(window.activeTextEditor.document, 'fixed');
        item.command = command;
        return item;
      },
    }, { providedCodeActionKinds: [Kind.QuickFix] }),
    languages.registerCodeActionsProvider(selector, {
      provideCodeActions() {
        seen.push('source');
        return [action('Organize', Kind.SourceOrganizeImports)];
      },
    }, { providedCodeActionKinds: [Kind.Source] }),
    languages.registerRenameProvider(selector, {
      prepareRename(doc, pos) {
        if (pos.character === 5) throw new Error('Cannot rename here');
        if (pos.character === 1) return range;
        if (pos.character === 4) return { range, placeholder: 'custom' };
      },
      provideRenameEdits(doc, pos, name) { return replace(doc, name); },
    }),
    languages.registerHoverProvider(selector, { provideHover: () => new v.Hover('regular') }),
    languages.registerDefinitionProvider(selector, { provideDefinition: () => [symbol, symbol] }),
    languages.registerDefinitionProvider({ ...selector, exclusive: true }, {
      async provideDefinition(doc, pos) {
        const delegated = await run('experimental.executeDefinitionProvider_recursive', doc.uri, pos);
        return [new v.Location(doc.uri, range), ...delegated];
      },
    }),
    languages.registerReferenceProvider(selector, { provideReferences: () => [symbol, symbol] }),
    languages.registerTypeDefinitionProvider(selector, { provideTypeDefinition: () => symbol }),
    languages.registerDeclarationProvider(selector, { provideDeclaration: () => symbol }),
    languages.registerImplementationProvider(selector, { provideImplementation: () => symbol }),
    languages.registerStructuralDiffProvider(selector, {
      async provideStructuralDiff(original, modified, diff, token) {
        if (mode === 'waitingDiff') await wait(token, 'diff');
        const file = doc => ({ name: doc.fileName, kind: v.SymbolKind.File, range: new Range(0, 0, 1, 0) });
        const changes = key => diff.changes.flatMap((change, textChangeIndex) => {
          const range = change[key];
          if (!(range instanceof Range)) throw new Error('Expected a typed change range');
          return range.isEmpty ? [] : [{ textChangeIndex, range, classification: v.StructuralDiffClassification.Implementation }];
        });
        return { root: { id: 'file', originalItem: file(original), modifiedItem: file(modified),
          originalChanges: changes('originalRange'), modifiedChanges: changes('modifiedRange') }, isIncomplete: false };
      },
    }),
    commands.registerCommand('test.providers', async options => {
      mode = options.mode;
      seen = [];
      resolved = [];
      const doc = window.activeTextEditor.document;
      const uri = options.other ? v.Uri.joinPath(workspace.workspaceFolders[0].uri, 'other.js') : doc.uri;
      const pos = new Position(0, options.column ?? 1);
      if (mode === 'commands') {
        const all = await commands.getCommands();
        const visible = await commands.getCommands(true);
        const list = () => run('resolveNotebookContentProviders');
        const before = await list();
        const serializer = workspace.registerNotebookSerializer('gpui-demo', {}, {
          transientOutputs: true, transientCellMetadata: { state: true },
        });
        const during = await list();
        serializer.dispose();
        return report({
          internal: all.includes('_executeCodeActionProvider') && !visible.includes('_executeCodeActionProvider'),
          aliases: ['executeCodeActionProvider', 'executeCodeLensProvider', 'executeDocumentSymbolProvider',
            'executeStructuralDiffProvider', 'prepareRename', 'provideDocumentSemanticTokens',
            'resolveNotebookContentProviders'].every(name => visible.includes('vscode.' + name)),
          before, during, after: await list(),
        });
      }
      if (mode === 'prepare' || mode === 'rename') {
        try {
          if (mode === 'rename') {
            const edits = await run('executeDocumentRenameProvider', uri, pos, 'newName');
            return report(edits instanceof v.WorkspaceEdit && edits.get(uri)[0].newText);
          }
          const loc = await run('prepareRename', uri, pos);
          return report([loc.range instanceof Range, loc.range.start.character, loc.range.end.character, loc.placeholder]);
        } catch (error) { return report(error.message); }
      }
      if (mode === 'recursive') {
        const result = [];
        for (const kind of ['Definition', 'Declaration', 'TypeDefinition', 'Implementation', 'Reference', 'Hover']) {
          const id = 'experimental.execute' + kind + 'Provider' + (kind === 'Reference' ? '' : '_recursive');
          const entries = await run(id, uri, pos);
          result.push([kind, entries.length, entries[0] instanceof (kind === 'Hover' ? v.Hover : v.Location)]);
        }
        const outer = await run('executeDefinitionProvider', uri, pos);
        return report({ result, outer: outer.map(i => i.uri.scheme).sort() });
      }
      if (mode === 'diff' || mode === 'waitingDiff') {
        const before = options.other ? uri : v.Uri.parse('test-data:/original.js');
        const result = await run('executeStructuralDiffProvider', before, doc.uri);
        return report(result ? [result.root.id, result.root.modifiedItem.range instanceof Range,
          result.root.originalChanges[0].classification, result.context.changes[0].modifiedRange.start.character,
          doc.getText(result.context.changes[0].modifiedRange), result.isIncomplete, window.activeTextEditor.document === doc] : null);
      }
      diagnostics.set(uri, [problem]);
      const selected = Array.isArray(options.range) ? new Range(...options.range) : options.range ? range : selection;
      const items = await run('executeCodeActionProvider', uri, selected, options.only, options.count);
      const list = items.map(item => item instanceof v.CodeAction
        ? [item.title, item.kind.value, item.isPreferred, item.edit instanceof v.WorkspaceEdit && item.edit.get(doc.uri)[0].newText,
          item.command?.arguments?.[0] === opaque]
        : [item.command, item.arguments[0] === opaque]);
      return report({ list, seen, resolved, runs, same: window.activeTextEditor.document === doc });
    }),
  );
};
