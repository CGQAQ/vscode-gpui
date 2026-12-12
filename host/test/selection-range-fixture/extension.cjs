const { commands, languages, window, Position, Range, SelectionRange } = require('vscode');

const selector = { scheme: 'file', language: 'javascript', pattern: '**/select.js' };
const report = value => window.showInformationMessage(JSON.stringify(value));
const span = (a, b, parent) => new SelectionRange(new Range(0, a, 0, b), parent);

function describe(node) {
  const spans = [];
  for (; node; node = node.parent) {
    const { start, end } = node.range;
    spans.push([node instanceof SelectionRange, start.line, start.character, end.line, end.character]);
  }
  return spans;
}

exports.activate = context => {
  let pause = false;
  const args = languages.registerSelectionRangeProvider(selector, {
    provideSelectionRanges(doc, positions, token) {
      if (pause) {
        pause = false;
        return new Promise(resolve => {
          token.onCancellationRequested(() => {
            report('cancelled');
            resolve([]);
          });
          report('waiting');
        });
      }
      if (doc.getText().startsWith('...')) {
        let parent;
        for (let i = doc.getText().length; i > 0; i--) parent = span(0, i, parent);
        return [parent];
      }
      return positions.map(pos => {
        const call = span(7, 18, span(3, 18)); // Invalid parent splits the emoji.
        return pos.character < 11 ? call : span(11, 18, call);
      });
    },
  });
  const call = languages.registerSelectionRangeProvider(selector, {
    provideSelectionRanges(doc, positions) {
      if (!doc.getText().includes('wrap')) return;
      return positions.map(pos => pos.character < 11 ? span(7, 18) : span(10, 17, span(7, 18)));
    },
  });
  context.subscriptions.push(
    args, call,
    commands.registerCommand('test.expandSelection', () => commands.executeCommand('editor.action.smartSelect.expand')),
    commands.registerCommand('test.shrinkSelection', () => commands.executeCommand('editor.action.smartSelect.shrink')),
    commands.registerCommand('test.selectionRangeApi', async () => {
      const doc = window.activeTextEditor.document;
      const positions = doc.getText() ? [new Position(0, 14), new Position(0, 9)] : [new Position(0, 0)];
      const result = await commands.executeCommand('vscode.executeSelectionRangeProvider', doc.uri, positions);
      return report(result.map(describe));
    }),
    commands.registerCommand('test.pauseRanges', () => {
      pause = true;
      return report('armed');
    }),
    commands.registerCommand('test.removeRanges', () => args.dispose()),
  );
};
