const {
  commands, languages, window, workspace, Uri, Position, Range, TextEdit, MarkdownString, SnippetString,
  CompletionItem, CompletionList, CompletionItemKind, CompletionItemTag, CompletionTriggerKind,
} = require('vscode');

const range = r => [r.start.line, r.start.character, r.end.line, r.end.character];
const label = item => item.label.label ?? item.label;
function describe(item) {
  const snippet = item.insertText instanceof SnippetString;
  return {
    label: item.label, kind: CompletionItemKind[item.kind], snippet,
    text: snippet ? item.insertText.value : item.insertText,
    range: item.range instanceof Range ? range(item.range) : [range(item.range.inserting), range(item.range.replacing)],
    edit: item.textEdit?.newText, detail: item.detail, filterText: item.filterText, sortText: item.sortText,
    preselect: item.preselect, deprecated: item.tags?.includes(CompletionItemTag.Deprecated),
    commit: item.commitCharacters, keepWhitespace: item.keepWhitespace,
    markdown: item.documentation instanceof MarkdownString ? item.documentation.value : undefined,
    additional: item.additionalTextEdits?.map(edit => [edit instanceof TextEdit, range(edit.range), edit.newText]),
    command: item.command?.command,
  };
}

exports.activate = context => {
  const selector = { language: 'javascript', scheme: 'file', pattern: '**/test.js' };
  const resolved = [];
  let invocation, executed = 0;
  context.subscriptions.push(
    languages.registerCompletionItemProvider(selector, {
      provideCompletionItems(doc, position, _token, trigger) {
        invocation = [CompletionTriggerKind[trigger.triggerKind], trigger.triggerCharacter, position.line, position.character];
        if (doc.getText() === 'fallback') return [];
        const first = new CompletionItem({ label: 'alpha', description: 'fixture' }, CompletionItemKind.Function);
        first.insertText = new SnippetString('call(${1:x})$0');
        first.sortText = '01';
        first.filterText = 'findMe';
        first.keepWhitespace = true;
        first.preselect = true;
        first.commitCharacters = ['.', '('];
        first.tags = [CompletionItemTag.Deprecated];
        first.command = { command: 'test.afterApiItem', title: 'After', arguments: [doc.uri, { value: 42 }] };
        const plain = new CompletionItem('zeta', CompletionItemKind.Field);
        plain.range = new Range(position.line, 0, position.line, position.character);
        plain.insertText = 'z';
        plain.sortText = '20';
        plain.additionalTextEdits = [TextEdit.insert(new Position(0, 0), 'eager')];
        const snippet = new CompletionItem('pair', CompletionItemKind.Snippet);
        snippet.sortText = '00';
        snippet.insertText = new SnippetString('(${1:left}, ${2:right})$0');
        return new CompletionList([snippet, plain, first], true);
      },
      resolveCompletionItem(item) {
        resolved.push(label(item));
        item.detail = 'Resolved ' + label(item);
        item.documentation = new MarkdownString('**details**');
        item.additionalTextEdits = [TextEdit.insert(new Position(0, 0), 'lazy')];
        return item;
      },
    }, '('),
    languages.registerCompletionItemProvider(selector, {
      provideCompletionItems(doc) {
        if (doc.getText() === 'fallback') return;
        return [Object.assign(new CompletionItem('beta'), { sortText: '10' })];
      },
    }),
    languages.registerCompletionItemProvider('*', {
      provideCompletionItems: () => [new CompletionItem('fallback')],
    }),
    commands.registerCommand('test.afterApiItem', (uri, { value }) => {
      executed++;
      return [uri instanceof Uri, uri.fsPath, value];
    }),
    commands.registerCommand('test.completionApi', async ({ trigger, count, run, name, at } = {}) => {
      const editor = window.activeTextEditor;
      const uri = name ? Uri.joinPath(workspace.workspaceFolders[0].uri, name) : editor.document.uri;
      const pos = at ? new Position(...at) : editor.selection.active;
      resolved.length = 0;
      invocation = undefined;
      const result = await commands.executeCommand('vscode.executeCompletionItemProvider', uri, pos, trigger, count);
      let commandResult;
      if (run) {
        // The original command and its typed arguments must outlive list disposal.
        await new Promise(resolve => setTimeout(resolve, 150));
        const command = result.items[0].command;
        commandResult = await commands.executeCommand(command.command, ...command.arguments);
      }
      return window.showInformationMessage(JSON.stringify({
        list: result instanceof CompletionList, incomplete: result.isIncomplete, items: result.items.map(describe),
        invocation, resolved, executed, commandResult,
      }));
    }),
  );
};
