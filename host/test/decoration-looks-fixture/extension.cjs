const { commands, DecorationRangeBehavior, MarkdownString, OverviewRulerLane, Range, ThemeColor, Uri, window } = require('vscode');

exports.activate = context => {
  const file = name => Uri.joinPath(context.extensionUri, name);
  // Each name is also the word in the file that has the decoration.
  const types = {
    letters: { color: '#ff7b72', fontWeight: 'bold', fontStyle: 'italic', textDecoration: 'underline wavy #56d364' },
    struck: { textDecoration: 'line-through', opacity: '0.5' },
    box: { backgroundColor: '#264f78', border: '2px solid #ffa657', borderRadius: '4px' },
    frame: { outline: '1px dashed', outlineColor: new ThemeColor('editorWarning.foreground'), cursor: 'pointer' },
    spread: { letterSpacing: '6px', backgroundColor: '#ffffff22' },
    whole: {
      isWholeLine: true, backgroundColor: '#23863655', borderWidth: '0 0 2px 0', borderStyle: 'solid', borderColor: '#3fb950',
      overviewRulerColor: '#3fb950', overviewRulerLane: OverviewRulerLane.Full,
    },
    note: { after: { contentText: '  who changed it', color: new ThemeColor('editorCodeLens.foreground'), margin: '0 0 0 3em', fontStyle: 'italic' } },
    pill: {
      after: {
        contentText: 'NEW', color: '#ffffff', backgroundColor: '#1f6feb', margin: '0 1ch 0 1ch', border: '1px solid #79c0ff',
        // Extensions reach what the API has no option for in this way.
        textDecoration: 'none; border-radius: 4px; padding: 0 5px; font-size: 0.8em',
      },
    },
    swatch: { before: { contentText: '', backgroundColor: '#d2a8ff', width: '12px', height: '12px', margin: '0 28px 0 0' } },
    picture: { before: { contentIconPath: file('icon.svg'), margin: '0 6px 0 0' } },
    gutter: { gutterIconPath: file('icon.svg'), gutterIconSize: 'contain' },
    dot: { gutterIconPath: file('../walkthroughs-fixture/media/dark.png').fsPath, gutterIconSize: '60%', backgroundColor: '#f0883e33' },
    themed: {
      backgroundColor: '#888888', after: { contentText: 'any', color: '#888888' },
      light: { backgroundColor: '#ffd33d', after: { contentText: 'light' } },
      dark: { backgroundColor: '#5a32a3', after: { contentText: 'dark' } },
    },
    own: { after: { color: '#79c0ff' } },
    open: { backgroundColor: '#1158c7' },
    closed: { backgroundColor: '#1158c7', rangeBehavior: DecorationRangeBehavior.ClosedClosed },
  };
  const known = new Map();
  const range = (document, name) => {
    const at = document.getText().indexOf(name);
    return new Range(document.positionAt(at), document.positionAt(at + name.length));
  };
  const kind = name => {
    if (!known.has(name)) known.set(name, window.createTextEditorDecorationType(types[name]));
    return known.get(name);
  };
  context.subscriptions.push(commands.registerCommand('looks.show', (...names) => {
    const editor = window.activeTextEditor;
    for (const name of names.length ? names : Object.keys(types)) {
      const place = range(editor.document, name);
      editor.setDecorations(kind(name), name === 'own' ? [
        { range: place, renderOptions: { after: { contentText: ' first' } } },
        { range: range(editor.document, 'other'), renderOptions: { after: { contentText: ' second', color: '#ffa657' } } },
      ] : [place]);
    }
  }), commands.registerCommand('looks.everywhere', () => {
    for (const editor of window.visibleTextEditors) {
      const names = Object.keys(types).filter(name => editor.document.getText().includes(name));
      for (const name of names) editor.setDecorations(kind(name), [range(editor.document, name)]);
    }
  }), commands.registerCommand('looks.texts', () => {
    window.showInformationMessage(JSON.stringify(window.visibleTextEditors.map(editor => editor.document.getText())));
  }), commands.registerCommand('looks.many', () => {
    // A word in each sentence, and a text of its own at the end.
    const editor = window.activeTextEditor;
    const places = editor.document.getText().matchAll(/words of.*?ranges/g);
    const ranges = Array.from(places, ({ index, 0: { length } }) =>
      [index, index + 5, index + length].map(at => editor.document.positionAt(at)));
    editor.setDecorations(kind('box'), ranges.map(([start, end]) => new Range(start, end)));
    editor.setDecorations(kind('own'), ranges.map(([, , end], at) =>
      ({ range: new Range(end, end), renderOptions: { after: { contentText: `  line ${at + 1}` } } })));
  }), commands.registerCommand('looks.say', () => {
    const editor = window.activeTextEditor;
    const rich = Object.assign(new MarkdownString('', true), { isTrusted: { enabledCommands: ['looks.show'] }, baseUri: file('') });
    rich.appendMarkdown('$(edit) [$(edit~spin) all](command:looks.show) ![face](a.png|width=32,height=16 "Ann") `$(edit)` $(no-such-icon)|');
    rich.appendText(' $(edit)');
    const says = ['plain $(edit)', [rich, ' ', '*two*'], 'plain $(edit)', ' '];
    const type = window.createTextEditorDecorationType({});
    editor.setDecorations(type, says.map((hoverMessage, at) => ({ range: new Range(0, at, 0, at + 1), hoverMessage })));
  }), commands.registerCommand('looks.hide', (...names) => {
    for (const name of names) {
      known.get(name)?.dispose();
      known.delete(name);
    }
  }));
};
