const {
  commands, languages, window, Position, Range, MultiDocumentHighlight, DocumentHighlight, DocumentHighlightKind: Kind,
} = require('vscode');

const selector = { language: 'javascript', scheme: 'file', pattern: '**/multi-*.js' };
const report = value => window.showInformationMessage(JSON.stringify(value));
const hit = (start, end, kind) => new DocumentHighlight(new Range(0, start, 0, end), kind);
const group = (doc, items) => new MultiDocumentHighlight(doc.uri, items);
function occurrences(doc, primary) {
  return Array.from(doc.getText().matchAll(/\bcount\b/g), ({ index }, i) =>
    new DocumentHighlight(new Range(doc.positionAt(index), doc.positionAt(index + 5)),
      primary && !i ? Kind.Write : Kind.Read));
}

exports.activate = context => {
  let mode, pause;
  const calls = [];
  const command = (name, run) => context.subscriptions.push(commands.registerCommand('test.multi.' + name, run));
  const single = languages.registerDocumentHighlightProvider(selector, {
    provideDocumentHighlights(doc) {
      calls.push('single');
      const [first] = occurrences(doc, true);
      return first ? [new DocumentHighlight(first.range, Kind.Text)] : [];
    },
  });
  const multi = languages.registerMultiDocumentHighlightProvider(selector, {
    provideMultiDocumentHighlights(doc, position, others, token) {
      calls.push({
        primary: [doc.uri.fsPath, doc.version, window.activeTextEditor?.document === doc],
        at: position instanceof Position && [position.line, position.character],
        others: others.map(other => [other.uri.fsPath, other.version, other.isDirty,
          window.visibleTextEditors.some(editor => editor.document === other)]),
      });
      if (pause) {
        pause = false;
        return new Promise(resolve => {
          token.onCancellationRequested(() => {
            report('cancelled');
            resolve([group(doc, [hit(0, 1)])]); // Late results must not repaint.
          });
          report('waiting');
        });
      }
      if (mode === 'decline') return;
      if (mode === 'empty') return [];
      const items = occurrences(doc, true);
      if (!items.some(item => item.range.contains(position))) return [];
      if (mode === 'large') return [
        group(doc, items), group(others[0], Array.from({ length: 5100 }, (_, i) => hit(i, i + 1))),
      ];
      if (mode === 'invalid') {
        const [peer] = others;
        const [a, b] = occurrences(peer, false);
        return [
          group(doc, [items[1]]), group(doc, [items[0], items[1]]),
          // A malformed kind must not mask a valid hit at the same range.
          group(peer, [b, hit(2, 3), hit(3, 4), hit(0, 0), hit(0, 100), hit(7, 12, 37)]),
          group(peer, [a, b]),
          ...[{ query: 'copy' }, { fragment: 'cell' }, { authority: 'remote' }, { scheme: 'untitled' }]
            .map(parts => new MultiDocumentHighlight(peer.uri.with(parts), [hit(0, 2)])),
          new MultiDocumentHighlight(doc.uri.with({ path: doc.uri.path.replace('main', 'hidden') }), [hit(0, 2)]),
        ];
      }
      return [group(doc, items), ...others.map(other => group(other, occurrences(other, false)))];
    },
  });
  context.subscriptions.push(single, multi);
  command('inspect', () => report(calls.splice(0)));
  command('pause', () => { pause = true; return report('armed'); });
  command('mode', value => { mode = value; return report(value); });
  command('dispose', () => multi.dispose());
  command('disposeSingle', () => single.dispose());
  command('backup', () => {
    context.subscriptions.push(languages.registerMultiDocumentHighlightProvider('*', {
      provideMultiDocumentHighlights(doc, _position, others) {
        calls.push('backup');
        return [group(doc, [hit(0, 3)]), ...others.map(other => group(other, [hit(0, 2)]))];
      },
    }));
  });
  command('api', async () => {
    const doc = window.activeTextEditor.document;
    const items = await commands.executeCommand('vscode.executeDocumentHighlights', doc.uri, new Position(0, 5));
    return report(items?.map(item => [item instanceof DocumentHighlight, item.kind, item.range.start.character]) ?? null);
  });
};
