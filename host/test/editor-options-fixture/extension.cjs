const v = require('vscode');
exports.activate = context => {
  const events = [];
  const read = o => [o.tabSize, o.indentSize, o.insertSpaces];
  const say = value => v.window.showInformationMessage(JSON.stringify(value));
  context.subscriptions.push(
    v.window.onDidChangeTextEditorOptions(e => events.push([e.textEditor.document.fileName, ...read(e.options)])),
    v.commands.registerCommand('test.options', async (values, command) => {
      const editor = v.window.activeTextEditor;
      if (values) editor.options = values;
      if (command) await v.commands.executeCommand(command);
      return say({ current: read(editor.options), events: events.splice(0) });
    }),
    v.languages.registerDocumentFormattingEditProvider('plaintext', {
      provideDocumentFormattingEdits(_doc, options) {
        say([options.tabSize, options.insertSpaces]);
        return [];
      }
    })
  );
};
