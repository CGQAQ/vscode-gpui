const { commands, languages, window, CompletionItem, Position, Range, SnippetString, TextEdit } = require('vscode');

const selector = { scheme: 'file', language: 'javascript', pattern: '**/replace.js' };

exports.activate = context => {
  context.subscriptions.push(
    commands.registerCommand('test.didReplace', range =>
      window.showInformationMessage(JSON.stringify({
        typed: range instanceof Range, text: window.activeTextEditor.document.getText(),
      }))),
    languages.registerCompletionItemProvider(selector, {
      provideCompletionItems(doc, position) {
        const line = doc.lineAt(position.line);
        const span = (start, end) => new Range(position.line, start, position.line, end);
        if (line.text === 'single') {
          const item = new CompletionItem('singular');
          item.range = line.range;
          return [item];
        }
        if (line.text === '🐈 con-old;') {
          const item = new CompletionItem('console.log');
          item.range = { inserting: span(3, 6), replacing: span(3, 10) };
          item.insertText = new SnippetString('console.log(${1:value})$0');
          return [item];
        }
        if (line.text === 'conbad') {
          const item = new CompletionItem('mismatched');
          item.range = { inserting: span(0, 3), replacing: span(1, 6) };
          return [item];
        }
        const first = new CompletionItem(line.text === 'conrank' ? 'con' : 'contact');
        first.sortText = '01';
        const second = new CompletionItem('console');
        second.preselect = true;
        second.sortText = '02';
        return [first, second];
      },
      resolveCompletionItem(item) {
        if (item.label === 'console.log') {
          item.additionalTextEdits = [TextEdit.insert(new Position(0, 0), 'import x;\n')];
          item.command = { command: 'test.didReplace', title: 'After replacement', arguments: [item.range.replacing] };
        }
        return item;
      },
    }),
  );
};
