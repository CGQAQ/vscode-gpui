const { commands, languages, window, CompletionItem, CompletionItemKind, SnippetString, Position } = require('vscode');
const choice = 'const ${1|red,green,blue|} = "$1"; // ${2:note}$0';

exports.activate = context => {
  context.subscriptions.push(
    commands.registerCommand('test.insertChoice', () => window.activeTextEditor.insertSnippet(new SnippetString(choice))),
    commands.registerCommand('test.insertPair', () =>
      window.activeTextEditor.insertSnippet(new SnippetString('const ${1:key} = { $1: ${2:value} };$0'))),
    commands.registerCommand('test.insertTemplate', async (template, positions) => {
      const where = positions?.map(([line, character]) => new Position(line, character));
      const ok = await window.activeTextEditor.insertSnippet(new SnippetString(template), where)
        .then(result => result, err => err.message);
      await window.showInformationMessage(JSON.stringify(ok));
    }),
    languages.registerCompletionItemProvider({ language: 'javascript', pattern: '**/snippets.js' }, {
      provideCompletionItems(document, position) {
        if (document.lineAt(position.line).text === 'cho') {
          const item = new CompletionItem('choice', CompletionItemKind.Snippet);
          item.insertText = new SnippetString(choice);
          return [item];
        }
        const item = new CompletionItem('pair', CompletionItemKind.Snippet);
        item.insertText = new SnippetString('pair(${1:left}, ${2:right}$0)');
        return [item];
      },
    }),
  );
};
