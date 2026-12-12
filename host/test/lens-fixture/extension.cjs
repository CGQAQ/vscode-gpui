const {
  CodeLens, EventEmitter, Range, Selection, Uri, commands, languages, window,
} = require('vscode');

const selector = { scheme: 'file', language: 'javascript', pattern: '**/lenses.js' };
const report = value => window.showInformationMessage(JSON.stringify(value));
const action = (title, range) => ({ title, command: 'test.selectLens', arguments: [range] });

exports.activate = context => {
  const changes = new EventEmitter();
  let changed = false, pause;
  function wait(token) {
    pause = undefined;
    return new Promise(resolve => {
      token.onCancellationRequested(() => {
        report('cancelled');
        resolve(undefined);
      });
      report('waiting');
    });
  }
  const provider = languages.registerCodeLensProvider(selector, {
    onDidChangeCodeLenses: changes.event,
    provideCodeLenses(doc, token) {
      if (pause === 'provide') return wait(token);
      const text = doc.getText();
      if (text === 'many') {
        const range = new Range(0, 0, 0, 4);
        const command = { ...action('x'.repeat(257), range), tooltip: 'y'.repeat(1025) };
        return Array.from({ length: 505 }, () => new CodeLens(range, command));
      }
      if (text.startsWith('🐈')) {
        const range = new Range(0, 2, 0, 3);
        const command = action('jump\nto\tname', range);
        return [
          new CodeLens(new Range(0, 1, 0, 3), command),
          new CodeLens(new Range(0, 0, 0, 1), command),
          new CodeLens(new Range(0, 7, 0, 9), command),
          new CodeLens(new Range(1, 0, 1, 0), command),
          new CodeLens(range, { command: '', title: 'no command' }),
          new CodeLens(range, action('\n ', range)),
          new CodeLens(range, command),
        ];
      }
      const offset = text.indexOf('greet');
      if (offset < 0) return [];
      const name = new Range(doc.positionAt(offset), doc.positionAt(offset + 5));
      const end = doc.lineAt(name.start.line).range.end;
      const position = new Range(end, end);
      // Deliberately return the eager lens first to exercise range ordering.
      return [new CodeLens(position, action('Go to end', position)), new CodeLens(name)];
    },
    resolveCodeLens(lens, token) {
      if (pause === 'resolve') return wait(token);
      lens.command = {
        ...action(changed ? 'Select function name' : 'Select greet', lens.range),
        tooltip: 'Select the function name',
      };
      return lens;
    },
  });
  context.subscriptions.push(
    changes, provider,
    commands.registerCommand('test.selectLens', range => {
      if (!(range instanceof Range)) throw new Error('Lost the original CodeLens argument');
      window.activeTextEditor.selection = new Selection(range.start, range.end);
    }),
    commands.registerCommand('test.changeLenses', () => {
      changed = !changed;
      changes.fire();
    }),
    commands.registerCommand('test.removeLenses', () => provider.dispose()),
    commands.registerCommand('test.pauseLenses', phase => {
      pause = phase;
      return report('armed');
    }),
    commands.registerCommand('test.lensesApi', async (count, path) => {
      const uri = path ? Uri.file(path) : window.activeTextEditor.document.uri;
      const lenses = await commands.executeCommand('vscode.executeCodeLensProvider', uri, count);
      return report(lenses.map(lens => [
        lens instanceof CodeLens, lens.range.start.character, lens.isResolved, lens.command?.title,
        lens.command?.command, lens.command?.arguments?.[0] instanceof Range,
      ]));
    }),
  );
};
