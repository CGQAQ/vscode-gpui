const { commands, languages, window, CompletionItem, Position, Range, SnippetString, TextEdit } = require('vscode');

const suggest = () => commands.executeCommand('editor.action.triggerSuggest');
const message = text => window.showInformationMessage(text);
const waiting = (name, token) => new Promise(resolve => {
  token.onCancellationRequested(() => {
    message('Cancelled ' + name);
    resolve();
  });
  message('Waiting ' + name);
});

exports.activate = context => {
  let resolved = 0, accepted = 0;
  context.subscriptions.push(
    commands.registerCommand('test.triggerCompletion', suggest),
    commands.registerCommand('test.completionStats', () => message(JSON.stringify({ resolved, accepted }))),
    commands.registerCommand('test.completionAccepted', async ({ name }) => {
      accepted++;
      await message('Completion accepted ' + name);
      await suggest();
    }),
    languages.registerCompletionItemProvider('javascript', {
      provideCompletionItems() {
        const item = new CompletionItem('answer');
        item.detail = 'Auto import from ./answer';
        item.insertText = new SnippetString('answer()$0');
        item.command = { command: 'test.completionAccepted', title: 'Accepted', arguments: [{ name: 'answer' }] };
        return [item];
      },
      resolveCompletionItem(item) {
        resolved++;
        item.additionalTextEdits = [TextEdit.insert(new Position(0, 0), 'import { answer } from "./answer";\n')];
        return item;
      },
    }),
    languages.registerCompletionItemProvider({ language: 'plaintext', pattern: '**/completion-protocol.txt' }, {
      provideCompletionItems(doc, position, token) {
        const mode = doc.lineAt(0).text;
        if (mode === 'wait') return waiting('provider', token);
        if (mode === 'many') return Array.from({ length: 2100 }, (_, i) => new CompletionItem(String(i)));
        if (position.character < 3) return [];
        const eager = new CompletionItem('snippet');
        eager.range = new Range(position.translate(0, -3), position);
        eager.insertText = new SnippetString('start\nend');
        eager.additionalTextEdits = [
          TextEdit.insert(new Position(2, 0), 'after\n'),
          TextEdit.replace(new Range(0, 0, 0, 2), 'before\n'),
        ];
        const overlap = new CompletionItem('overlap');
        overlap.additionalTextEdits = [TextEdit.insert(position.translate(0, -1), 'bad')];
        const split = new CompletionItem('split');
        split.additionalTextEdits = [TextEdit.insert(new Position(0, 1), 'bad')];
        const outside = new CompletionItem('outside');
        outside.additionalTextEdits = [TextEdit.insert(new Position(99, 0), 'bad')];
        return [eager, overlap, split, outside, new CompletionItem('delayed')];
      },
      resolveCompletionItem(item, token) {
        if (item.label === 'delayed') return waiting('resolve', token);
      },
    }),
  );
};
