const vscode = require('vscode');
const {
  commands, languages, window, CompletionItem, CompletionItemKind: Kind, CompletionItemTag, CompletionList,
  CompletionTriggerKind, MarkdownString, Range, SnippetString, TextEdit,
} = vscode;

exports.activate = context => {
  const asked = [], resolved = [];
  const note = (name, position, { triggerKind, triggerCharacter }) =>
    asked.push([name, position.character, CompletionTriggerKind[triggerKind], triggerCharacter ?? null].join(' '));
  const item = (label, kind = Kind.Function, extra = {}) => Object.assign(new CompletionItem(label, kind), extra);
  const provider = (name, provide, resolveCompletionItem) => ({
    provideCompletionItems(doc, position, _token, trigger) {
      note(name, position, trigger);
      return provide(doc, position);
    },
    resolveCompletionItem,
  });
  let late;
  context.subscriptions.push(
    commands.registerCommand('test.asked', () => window.showInformationMessage(JSON.stringify({ asked: asked.splice(0), resolved: resolved.splice(0) }))),
    commands.registerCommand('test.late', () => {
      if (late) late = late.dispose();
      else late = languages.registerCompletionItemProvider('plaintext', { provideCompletionItems: () => [item('late')] });
    }),
    languages.registerCompletionItemProvider('plaintext', provider('steady', (doc, position) => {
      if (doc.getText().includes('only words')) return;
      const line = position.line;
      return [
        item({ label: 'steady', detail: '(a, b)', description: 'module' }, Kind.Method, {
          detail: 'steady(a, b): void', documentation: 'Plain *text*', commitCharacters: ['(', '.', '->'],
        }),
        item('old', Kind.Variable, { tags: [CompletionItemTag.Deprecated] }),
        item('both', Kind.Class, { insertText: 'first\nsecond' }),
        // None of these fit the line, so nobody sees them.
        item('elsewhere', Kind.Class, { range: new Range(line + 1, 0, line + 1, 0) }),
        item('behind', Kind.Class, { range: new Range(line, 0, line, 0) }),
        item('', Kind.Class),
      ].filter(({ label }) => position.character > 0 || label !== 'behind');
    }, value => {
      resolved.push(value.label.label ?? value.label);
      if (value.label === 'old') {
        value.detail = 'Resolved detail';
        value.documentation = new MarkdownString('**Resolved**');
      }
      return value;
    }), '.', '/'),
    languages.registerCompletionItemProvider('plaintext', provider('partial', (doc, position) => {
      if (doc.getText().includes('only words')) return;
      return new CompletionList([
        item('partial' + position.character, Kind.Keyword),
        item('again', Kind.Keyword, { command: { command: 'editor.action.triggerSuggest', title: '' } }),
        item('field', Kind.Property, { insertText: new SnippetString('{${1:name}}$0') }),
      ], true);
    })),
    languages.registerCompletionItemProvider('colors', {
      provideCompletionItems: () => [
        ['#Ff8000'], ['detail', '#f00'], ['inside', 'a red #f00'], ['first', undefined, new MarkdownString('rgb(255, 0, 0) is red')],
        ['last', undefined, 'Looks like hsla(120, 100%, 50%, 0.5)'], ['slash', undefined, 'rgb(0 128 128 / 50%)'],
        ['long', undefined, '#11223344'], ['middle', undefined, 'one #123 two'], ['short', undefined, '#12'],
      ].map(([label, detail, documentation]) => item(label, Kind.Color, { detail, documentation }))
        .concat(item('class', Kind.Class, { detail: '#f00' })),
    }),
    // Its import comes long after its text.
    languages.registerCompletionItemProvider('patient', {
      provideCompletionItems: () => [item('slow')],
      async resolveCompletionItem(value) {
        await new Promise(done => setTimeout(done, 600));
        value.additionalTextEdits = [TextEdit.insert(new vscode.Position(1, 0), 'import slow\n')];
        return value;
      },
    }, '@', 'ab'),
  );
};
