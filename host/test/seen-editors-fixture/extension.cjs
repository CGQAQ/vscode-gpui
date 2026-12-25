// Works with every editor on the screen, whatever is in it: it marks a word,
// and says which editors there are and what happens in them.
const { commands, DecorationRangeBehavior, Hover, InlayHint, languages, Location, Position, Range, Selection, SnippetString, TextEditorSelectionChangeKind, Uri, window, workspace } = require('vscode');

const last = path => path.split('/').at(-1);
/** Versions from Git say which ones they are. */
const name = ({ scheme, path, query }) => (scheme === 'file' ? '' : scheme + ':') + last(path) + (scheme === 'git' ? '@' + JSON.parse(query).ref : '');
const places = ranges => ranges.map(({ start, end }) => [start.line, start.character, end.line, end.character]);
const spot = ({ anchor, active }) => [anchor.line, anchor.character, active.line, active.character];

exports.activate = context => {
  const mark = window.createTextEditorDecorationType({
    backgroundColor: '#7a3e9d', rangeBehavior: DecorationRangeBehavior.ClosedClosed, overviewRulerColor: '#7a3e9d',
    after: { contentText: ' seen', color: '#e0b050' },
  });
  const events = [];
  const channel = window.createOutputChannel('Seen');
  let word, says;
  const mine = editor => editor.document.uri.scheme !== 'untitled';
  function show(editor) {
    if (!word || !mine(editor)) return;
    const { document } = editor, found = [];
    for (const { index } of document.getText().matchAll(new RegExp(word, 'g'))) {
      const range = new Range(document.positionAt(index), document.positionAt(index + word.length));
      found.push(says ? { range, hoverMessage: says + ' ' + (range.start.line + 1) } : range);
    }
    editor.setDecorations(mark, found);
  }
  /** The editor of a text, by its name. The last one wins. */
  const editor = text => {
    const found = window.visibleTextEditors.findLast(({ document }) => name(document.uri) === text);
    if (!found) throw new Error('No editor has ' + text);
    return found;
  };
  const active = () => window.activeTextEditor ? name(window.activeTextEditor.document.uri) : null;
  const run = {
    list: () => window.visibleTextEditors.map(({ document, viewColumn }) => [name(document.uri), document.languageId, viewColumn ?? null]).sort(),
    active,
    text: text => editor(text).document.getText(),
    ranges: text => places(editor(text).visibleRanges),
    selections: text => editor(text).selections.map(spot),
    mark: (text, hover) => { word = text; says = hover; window.visibleTextEditors.forEach(show); },
    reveal: (text, line, kind) => editor(text).revealRange(new Range(line, 0, line, 1), kind),
    select: (text, ...all) => { editor(text).selections = all.map(([a, b, c, d]) => new Selection(a, b, c, d)); },
    insert: (text, value) => editor(text).edit(edit => edit.insert(new Position(0, 0), value)),
    options: (text, options) => { Object.assign(editor(text).options, options); },
    snippet: (text, value) => editor(text).insertSnippet(new SnippetString(value), new Position(0, 0)),
    hovers: () => { context.subscriptions.push(languages.registerHoverProvider('*', { provideHover: (document, at) =>
      new Hover(['**' + document.languageId + '**', name(document.uri) + ' ' + document.getText(document.getWordRangeAtPosition(at))]) })); },
    hints: () => { context.subscriptions.push(languages.registerInlayHintsProvider('*', { provideInlayHints: ({ uri }) =>
      [new InlayHint(new Position(0, 1), ' in ' + name(uri))] })); },
    write: value => channel.append(value),
    clear: () => channel.clear(),
    show: () => channel.show(true),
    open: async path => { await workspace.openTextDocument(Uri.file(path)); },
    documents: () => workspace.textDocuments.map(({ uri }) => name(uri)).sort(),
    events: () => events.splice(0),
    diff: (left, right) => commands.executeCommand('vscode.diff', Uri.file(left), Uri.file(right), 'Two Texts'),
    peek: (path, line, start, end) => commands.executeCommand('editor.action.showReferences', window.activeTextEditor.document.uri,
      window.activeTextEditor.selection.active, [new Location(Uri.file(path), new Range(line, start, line, end))]),
    changes: (title, ...files) => commands.executeCommand('vscode.changes', title, files.map(([left, right]) => [right, left, right].map(Uri.file))),
  };
  context.subscriptions.push(
    channel, mark,
    window.onDidChangeVisibleTextEditors(editors => { events.push(['visible', editors.length]); editors.forEach(show); }),
    window.onDidChangeActiveTextEditor(() => events.push(['active', active()])),
    window.onDidChangeTextEditorSelection(({ textEditor, selections, kind }) => {
      events.push(['selection', name(textEditor.document.uri), selections.map(spot), TextEditorSelectionChangeKind[kind] ?? null]);
    }),
    window.onDidChangeTextEditorVisibleRanges(({ textEditor, visibleRanges }) => events.push(['ranges', name(textEditor.document.uri), places(visibleRanges)])),
    workspace.onDidChangeTextDocument(({ document }) => window.visibleTextEditors.filter(editor => editor.document === document).forEach(show)),
    commands.registerCommand('seen.run', async (what, ...args) => {
      try { window.showInformationMessage(JSON.stringify(await run[what](...args) ?? null)); }
      catch (error) { window.showErrorMessage(String(error)); }
    }),
  );
};
