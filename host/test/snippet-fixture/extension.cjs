const { commands, languages, window, CompletionItem, CompletionItemKind, SnippetString, Position } = require('vscode');
const { workspace, WorkspaceEdit, SnippetTextEdit, Range, Uri, TextEdit } = require('vscode');
const choice = 'const ${1|red,green,blue|} = "$1"; // ${2:note}$0';

exports.activate = context => {
  context.subscriptions.push(
    commands.registerCommand('test.workspaceTemplate', async (options = {}) => {
      const { uri } = window.activeTextEditor.document;
      const edit = new WorkspaceEdit();
      if (options.indent) {
        const change = SnippetTextEdit.replace(new Range(1, 2, 1, 6),
          new SnippetString(options.template ?? '$TM_SELECTED_TEXT\n${1:next} $TM_LINE_NUMBER $CURSOR_INDEX'));
        change.keepWhitespace = options.keepWhitespace;
        edit.set(uri, [change]);
      } else {
        edit.set(uri, [
          SnippetTextEdit.replace(new Range(0, 8, 0, 13), new SnippetString('$1 ${2:value}$0')),
          TextEdit.insert(new Position(0, 0), '// $1\n'),
          SnippetTextEdit.replace(new Range(0, 0, 0, 4), new SnippetString('${1:key}')),
        ]);
        if (options.partner !== false) {
          const other = Uri.joinPath(uri, '..', 'partner.js');
          edit.set(other, [SnippetTextEdit.replace(new Range(0, 0, 0, 4),
            new SnippetString('${1:done} ($TM_SELECTED_TEXT) $TM_FILENAME'))]);
        }
      }
      const ok = await workspace.applyEdit(edit);
      return window.showInformationMessage(JSON.stringify({ workspaceSnippet: ok }));
    }),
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
        if (document.lineAt(position.line).text === 'field') {
          const item = new CompletionItem('field', CompletionItemKind.Snippet);
          item.insertText = new SnippetString('${1:title} = ${1/(.*)/${1:/upcase}/};$0');
          return [item];
        }
        if (document.lineAt(position.line).text === 'var') {
          const item = new CompletionItem('variable', CompletionItemKind.Snippet);
          item.insertText = new SnippetString('${1:${TM_FILENAME_BASE/(.+)/${1:/capitalize}/}}.$1$0');
          return [item];
        }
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
