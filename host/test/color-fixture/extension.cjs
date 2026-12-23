const {
  commands, languages, window, Color, ColorInformation, ColorPresentation, Range, TextEdit, Uri,
} = require('vscode');

const report = value => window.showInformationMessage(JSON.stringify(value));
const selector = { scheme: 'file', language: 'javascript', pattern: '**/colors.js' };

exports.activate = context => {
  let pause = false;
  const provider = languages.registerColorProvider(selector, {
    provideDocumentColors(doc, token) {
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
      const text = doc.getText();
      const colors = [...text.matchAll(/#(?:ff6633|33bbff)(?:80)?/g)].map(match => {
        const [hex] = match, offset = match.index;
        const range = new Range(doc.positionAt(offset), doc.positionAt(offset + hex.length));
        const channels = hex.slice(1).match(/../g).map(pair => parseInt(pair, 16) / 255);
        return new ColorInformation(range, new Color(channels[0], channels[1], channels[2], channels[3] ?? 1));
      });
      if (text.startsWith('🐈') && colors.length) colors.push(
        new ColorInformation(new Range(0, 1, 0, 2), new Color(1, 0, 0, 1)),
        new ColorInformation(new Range(0, 0, 0, 200), new Color(0, 0, 0, 1)),
        new ColorInformation(new Range(0, 0, 0, 2), new Color(2, 0, 0, 1)),
        new ColorInformation(new Range(0, 0, 0, 2), new Color(0, 0, 0, NaN)),
        colors[0],
      );
      return colors.reverse();
    },
    provideColorPresentations(color, { document, range }) {
      if (!(range instanceof Range) || !(color instanceof Color) || document.getText(range) !== '#ff6633') return [];
      const label = 'rgba(' + [color.red, color.green, color.blue, color.alpha].join(',') + ')';
      const replacement = new ColorPresentation(label);
      replacement.textEdit = TextEdit.replace(range, label);
      replacement.additionalTextEdits = [TextEdit.insert(document.positionAt(0), '// palette\n')];
      return [replacement, new ColorPresentation('orange')];
    },
  });
  context.subscriptions.push(
    provider,
    commands.registerCommand('test.removeColors', () => provider.dispose()),
    commands.registerCommand('test.pauseColors', () => {
      pause = true;
      return report('armed');
    }),
    commands.registerCommand('test.colorApi', async path => {
      const uri = path ? Uri.file(path) : window.activeTextEditor.document.uri;
      const colors = await commands.executeCommand('vscode.executeDocumentColorProvider', uri);
      const orange = colors.find(item => item.color.red === 1);
      if (!orange) return report({ count: colors.length });
      const results = await commands.executeCommand('vscode.executeColorPresentationProvider',
        orange.color, { uri, range: orange.range });
      const first = results[0];
      return report({
        count: colors.length, typed: orange instanceof ColorInformation && orange.color instanceof Color &&
          orange.range instanceof Range && first instanceof ColorPresentation && first.textEdit instanceof TextEdit,
        labels: results.map(item => item.label), replacement: first.textEdit.newText,
        start: first.textEdit.range.start.character, extra: first.additionalTextEdits?.[0].newText,
        active: window.activeTextEditor.document.uri.fsPath,
      });
    }),
  );
};
