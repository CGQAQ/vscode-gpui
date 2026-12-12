// This fixture only uses public vscode APIs. The target has an astral
// character before the identifier, so UTF-16 column 3 is UTF-8 byte 5.
const {
  commands, languages, window, workspace, Uri, Position, Range,
  Hover, MarkdownString, Location, WorkspaceEdit, CodeAction, CodeActionKind,
} = require('vscode');

exports.activate = context => {
  const selector = { scheme: 'file', language: 'plaintext' };
  const target = Uri.joinPath(workspace.workspaceFolders[0].uri, 'target #1.txt');
  const source = new Range(0, 0, 0, 3);
  const symbol = new Range(0, 3, 0, 6);
  const toTarget = new Location(target, symbol);
  const report = obj => window.showInformationMessage(JSON.stringify(obj));
  const edit = (doc, name) => {
    const bulk = new WorkspaceEdit();
    bulk.replace(doc.uri, source, name);
    bulk.replace(target, symbol, name);
    return bulk;
  };
  context.subscriptions.push(
    languages.registerHoverProvider(selector, {
      provideHover(doc, position) {
        return new Hover(new MarkdownString('**' + doc.getText(source) + '** at ' + position.character));
      },
    }),
    languages.registerHoverProvider('plaintext', { provideHover: () => new Hover('Another provider') }),
    languages.registerHoverProvider('javascript', { provideHover: () => new Hover('Wrong language') }),
    languages.registerDefinitionProvider(selector, {
      provideDefinition(doc, position) {
        const link = {
          targetUri: target, targetRange: new Range(0, 0, 0, 6), targetSelectionRange: symbol,
          originSelectionRange: source,
        };
        return position.character === 2 ? [link] : [link, new Location(doc.uri, source), link];
      },
    }),
    languages.registerTypeDefinitionProvider(selector, { provideTypeDefinition: () => toTarget }),
    languages.registerDeclarationProvider(selector, { provideDeclaration: () => toTarget }),
    languages.registerImplementationProvider(selector, { provideImplementation: () => toTarget }),
    languages.registerReferenceProvider(selector, {
      provideReferences(doc, pos, context) {
        return context.includeDeclaration ? [new Location(doc.uri, source), toTarget] : [toTarget];
      },
    }),
    languages.registerRenameProvider(selector, {
      prepareRename(doc, pos) {
        if (pos.character > 2) throw new Error('Select the symbol.');
        return source;
      },
      provideRenameEdits: (doc, pos, name) => edit(doc, name),
    }),
    languages.registerCodeActionsProvider(selector, {
      provideCodeActions(doc, range) {
        const action = new CodeAction('Replace ' + doc.getText(source), CodeActionKind.QuickFix);
        action.isPreferred = true;
        action.command = { command: 'symbols.done', arguments: [range.start.character, range.end.character], title: 'Confirm' };
        const invalid = new CodeAction('Unavailable');
        invalid.disabled = { reason: 'Unavailable here' };
        return [invalid, action];
      },
      resolveCodeAction(action) {
        action.edit = new WorkspaceEdit();
        action.edit.replace(window.activeTextEditor.document.uri, source, 'fix');
        return action;
      },
    }),
    commands.registerCommand('symbols.done', (...args) => report(args)),
    commands.registerCommand('symbols.bulk', async () => report(await workspace.applyEdit(edit(window.activeTextEditor.document, 'two')))),
    commands.registerCommand('symbols.invalid', async () => {
      const bulk = edit(window.activeTextEditor.document, 'bad');
      bulk.deleteFile(target);
      return report(await workspace.applyEdit(bulk));
    }),
    commands.registerCommand('symbols.api', async () => {
      const doc = window.activeTextEditor.document;
      const run = (kind, ...args) => commands.executeCommand('vscode.execute' + kind + 'Provider', doc.uri, new Position(0, 1), ...args);
      const definitions = await run('Definition');
      const references = await run('Reference');
      const hovers = await run('Hover');
      const rename = await run('DocumentRename', 'hello');
      return report([
        definitions[0].targetSelectionRange.start.character,
        references[0] instanceof Location,
        hovers[0] instanceof Hover,
        rename instanceof WorkspaceEdit && rename.get(doc.uri)[0].newText,
      ]);
    }),
  );
};
