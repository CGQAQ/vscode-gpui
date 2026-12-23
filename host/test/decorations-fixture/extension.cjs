const { commands, Range, ThemeColor, Uri, window, workspace } = require('vscode');

exports.activate = context => {
  const line = window.createTextEditorDecorationType({
    isWholeLine: true, backgroundColor: 'rgba(30, 120, 64, .2)',
    light: { backgroundColor: new ThemeColor('diffEditor.insertedLineBackground') },
    gutterIconPath: Uri.parse('https://invalid.example/untrusted.svg'),
    overviewRulerColor: '#3ab', before: { contentText: 'note' },
  });
  const emphasis = window.createTextEditorDecorationType({
    color: '#123456', textDecoration: 'underline wavy', fontWeight: 'bold',
    dark: { color: 'red' }, backgroundColor: 'url(https://invalid.example/image)',
  });
  context.subscriptions.push(line, emphasis, commands.registerCommand('decorations.test', action => {
    const editor = window.activeTextEditor;
    switch (action) {
      case 'line': return editor.setDecorations(line, [new Range(1, 0, 1, 0), new Range(2, 0, 2, 1)]);
      case 'rich': return editor.setDecorations(emphasis, [{
        range: new Range(0, 2, 0, 4), hoverMessage: 'unsupported tooltip',
        renderOptions: {
          after: { contentText: 'two\nlines', margin: '0 0 0 2em' }, light: { after: { contentText: 'light' } },
        },
      }]);
      case 'replace': return editor.setDecorations(emphasis, [new Range(2, 0, 2, 1)]);
      case 'empty': return editor.setDecorations(emphasis, []);
      case 'dispose': return line.dispose();
      case 'listen':
        context.subscriptions.push(workspace.onDidChangeTextDocument(({ document }) => {
          if (document === editor.document) editor.setDecorations(line, [new Range(0, 0, 0, 0)]);
        }));
        return window.showInformationMessage('true');
    }
  }));
};
