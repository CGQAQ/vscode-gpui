const {
  commands, languages, Range, TextEdit, CancellationError, CodeAction, CodeActionKind, WorkspaceEdit, window, workspace, Uri,
} = require('vscode');

const first = new Range(0, 0, 0, 0).start;
const report = value => window.showInformationMessage(JSON.stringify(value));

exports.activate = context => {
  const calls = [];
  let resume, refuses = false;
  const fix = CodeActionKind.SourceFixAll.append('test');
  const organize = CodeActionKind.SourceOrganizeImports;
  context.subscriptions.push(
    languages.registerCodeActionsProvider('javascript', {
      provideCodeActions(doc, range, ctx) {
        calls.push(['action', ctx.only.value, doc.getText(range)]);
        const result = [];
        for (const kind of [fix, organize]) {
          if (!ctx.only.contains(kind)) continue;
          const action = new CodeAction(kind.value, kind);
          action.uri = doc.uri;
          action.unrelated = doc.getText() === 'other';
          result.push(action);
        }
        const disabled = new CodeAction('disabled', ctx.only);
        disabled.disabled = { reason: 'never' };
        result.push(disabled);
        return result;
      },
      resolveCodeAction(action) {
        const edit = action.edit = new WorkspaceEdit();
        const uri = action.unrelated ? Uri.file(action.uri.fsPath + '.other') : action.uri;
        edit.insert(uri, first, action.kind === fix ? 'fix ' : 'organize ');
        action.command = { command: 'test.saveCommand', title: 'After save action', arguments: [action.title] };
        return action;
      },
    }, { providedCodeActionKinds: [fix, organize] }),
    commands.registerCommand('test.saveCommand', kind => calls.push(['command', kind])),
    commands.registerCommand('test.saveLog', () => report(calls)),
    commands.registerCommand('test.continueSave', () => resume()),
    commands.registerCommand('test.refuseSave', () => { refuses = true; }),
    languages.registerDocumentFormattingEditProvider('javascript', {
      async provideDocumentFormattingEdits(doc, options) {
        calls.push(['format', options.tabSize, options.insertSpaces, doc.getText()]);
        if (doc.getText().endsWith('wait')) {
          await new Promise(resolve => {
            resume = resolve;
            report('waiting');
          });
        }
        if (refuses) throw new CancellationError();
        return [TextEdit.insert(first, 'formatted ')];
      },
    }),
    workspace.onWillSaveTextDocument(event => {
      calls.push(['willSave', event.reason, event.document.getText()]);
      event.waitUntil(Promise.resolve([TextEdit.insert(first, 'hook ')]));
    }),
    workspace.onWillSaveTextDocument(event => {
      calls.push(['second', event.document.getText()]);
    }),
    workspace.onDidSaveTextDocument(doc => calls.push(['saved', doc.getText()])),
  );
};
