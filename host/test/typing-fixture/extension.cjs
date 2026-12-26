// A small modal editor. It reads keys the way Vim extensions do, by
// registering the built-in typing commands and calling their default: forms.
const { commands, window, workspace, Range, TextEditorCursorStyle, TextEditorLineNumbersStyle } = require('vscode');

exports.activate = context => {
  const log = [];
  let insert = false, reading = [];
  const show = async () => {
    const editor = window.activeTextEditor;
    if (editor && reading.length) {
      editor.options.cursorStyle = insert ? TextEditorCursorStyle.Line : TextEditorCursorStyle.Block;
    }
    await commands.executeCommand('setContext', 'typing.insert', insert);
  };
  const mode = next => { insert = next; return show(); };
  const move = (to, by) => commands.executeCommand('cursorMove', { to, by });
  const actions = {
    i: () => mode(true),
    h: () => move('left', 'character'), l: () => move('right', 'character'),
    j: () => move('down', 'line'), k: () => move('up', 'line'),
    x: () => window.activeTextEditor.edit(edit => {
      const caret = window.activeTextEditor.selection.active;
      edit.delete(new Range(caret, caret.translate(0, 1)));
    }),
    // Commands of the editor itself.
    d: () => commands.executeCommand('editor.action.deleteLines'),
    t: () => commands.executeCommand('tab'),
    w: () => commands.executeCommand('cursorWordStartRight'),
    '\n': async () => { await move('down', 'line'); await move('wrappedLineStart'); },
  };
  // One key may depend on where the last one left the caret.
  let queue = Promise.resolve();
  const read = id => commands.registerCommand(id, args => {
    log.push([id, args]);
    if (insert) return commands.executeCommand('default:' + id, args);
    if (id === 'type') return queue = queue.then(actions[args.text]);
  });
  reading = ['type', 'compositionStart', 'compositionEnd', 'replacePreviousChar', 'compositionType', 'paste', 'cut'].map(read);
  context.subscriptions.push(...reading,
    window.onDidChangeActiveTextEditor(show),
    commands.registerCommand('typing.escape', () => mode(false)),
    commands.registerCommand('typing.log', () => window.showInformationMessage(JSON.stringify(log.splice(0)))),
    commands.registerCommand('typing.draft', async () => window.showTextDocument(await workspace.openTextDocument({ content: 'draft' }))),
    commands.registerCommand('typing.numbers', () => { window.activeTextEditor.options.lineNumbers = TextEditorLineNumbersStyle.Relative; }),
    commands.registerCommand('typing.options', () => {
      const { lineNumbers, cursorStyle } = window.activeTextEditor.options;
      return window.showInformationMessage(JSON.stringify([[lineNumbers, cursorStyle]]));
    }),
    commands.registerCommand('typing.stop', () => reading.splice(0).forEach(item => item.dispose())),
  );
  return show();
};
