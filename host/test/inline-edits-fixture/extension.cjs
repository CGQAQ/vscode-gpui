const {
  commands, languages, window, EventEmitter, InlineCompletionEndOfLifeReasonKind, InlineCompletionItem, Position, Range,
  Uri, WorkspaceEdit, workspace,
} = require('vscode');

// The comment at the end of the text says in JSON what to suggest.
exports.activate = context => {
  const changes = new EventEmitter();
  const stats = { asked: [], shown: 0, ended: [], commands: 0, names: [] };
  context.subscriptions.push(
    languages.registerInlineCompletionItemProvider('javascript', {
      onDidChange: changes.event,
      provideInlineCompletionItems(doc, position, info) {
        stats.asked.push(info.triggerKind);
        const wish = JSON.parse(/\/\/ (.*)$/.exec(doc.getText())?.[1] ?? '{}');
        const items = [];
        if (wish.ghost) items.push(new InlineCompletionItem(wish.ghost, new Range(position, position)));
        if (wish.jump) {
          const item = new InlineCompletionItem('', new Range(position, position));
          item.isInlineEdit = true;
          item.jumpToPosition = new Position(...wish.jump);
          items.push(item);
        }
        if (wish.edit) {
          const item = new InlineCompletionItem(wish.text, new Range(...wish.edit),
            { title: 'Done', command: 'test.editDone' });
          item.isInlineEdit = true;
          item.supportsRename = wish.rename;
          items.push(item);
        }
        // Another file, or the same one by its address.
        if (wish.file) for (const item of items) item.uri = Uri.joinPath(doc.uri, '..', wish.file);
        return items;
      },
      handleDidShowCompletionItem() { stats.shown++; },
      handleEndOfLifetime(_item, reason) { stats.ended.push(InlineCompletionEndOfLifeReasonKind[reason.kind]); },
    }),
    languages.registerRenameProvider('javascript', {
      provideRenameEdits(doc, position, name) {
        const edit = new WorkspaceEdit();
        const old = doc.getText(doc.getWordRangeAtPosition(position));
        for (const { index } of doc.getText().matchAll(new RegExp('\\b' + old + '\\b(?=.*;)', 'g'))) {
          edit.replace(doc.uri, new Range(doc.positionAt(index), doc.positionAt(index + old.length)), name);
        }
        return edit;
      },
    }),
    commands.registerCommand('github.copilot.nes.prepareRename', (_uri, _position, old, name) => {
      stats.names.push([old, name]);
      return 'yes';
    }),
    commands.registerCommand('test.editDone', () => { stats.commands++; }),
    commands.registerCommand('test.editsChanged', () => changes.fire()),
    commands.registerCommand('test.editsSetting', () => workspace.getConfiguration('editor').update('tabSize', 3, false)),
    commands.registerCommand('test.editStats', () => window.showInformationMessage(JSON.stringify(stats))),
  );
};
