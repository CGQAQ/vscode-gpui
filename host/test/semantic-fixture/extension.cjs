const {
  commands, languages, window, EventEmitter, Range, SemanticTokens, SemanticTokensBuilder, SemanticTokensLegend,
} = require('vscode');

const report = value => window.showInformationMessage(JSON.stringify(value));
const selector = { scheme: 'file', language: 'javascript', pattern: '**/tokens.js' };
const fullLegend = new SemanticTokensLegend(['string', 'comment'], ['readonly']);
const rangeLegend = new SemanticTokensLegend(['parameter', 'function'], ['declaration']);

exports.activate = context => {
  const changes = new EventEmitter(), rangeChanges = new EventEmitter();
  let changed = false, pause = false;

  function provide(doc, token, range) {
    if (pause) {
      pause = false;
      return new Promise(resolve => {
        token.onCancellationRequested(() => {
          report('cancelled');
          resolve(undefined);
        });
        report('waiting');
      });
    }
    const text = doc.getText();
    if (text === '🐈abc\r\nxyz') return new SemanticTokens(new Uint32Array([
      0, 0, 1, 0, 0, // splits the surrogate pair
      0, 1, 1, 0, 0, // starts in the surrogate pair
      0, 1, 2, 1, 1, // ab
      0, 1, 1, 0, 0, // overlap
      0, 1, 0, 0, 0, // empty
      0, 0, 1, 9, 0, // absent legend entry
      0, 0, 1, 0, 0, // c
      0, 1, 1, 0, 0, // past end of line
      1, 1, 2, 1, 0, // yz
      99, 0, 1, 1, 0, // past end of file
    ]));
    if (text.startsWith('many')) {
      const many = new SemanticTokensBuilder();
      for (let i = 0; i < text.length; i++) many.push(0, i, 1, i % 2, 0);
      return many.build();
    }
    const legend = range ? rangeLegend : fullLegend;
    const builder = new SemanticTokensBuilder(legend);
    for (const [i, name] of ['value', 'scale'].entries()) {
      const start = text.indexOf(name);
      if (start < 0) continue;
      const span = new Range(doc.positionAt(start), doc.positionAt(start + name.length));
      if (!range || range.contains(span)) {
        builder.push(span, legend.tokenTypes[changed ? 1 - i : i], i ? [] : legend.tokenModifiers);
      }
    }
    return builder.build('current');
  }

  const full = languages.registerDocumentSemanticTokensProvider(selector, {
    onDidChangeSemanticTokens: changes.event,
    provideDocumentSemanticTokens: (doc, token) => provide(doc, token),
  }, fullLegend);
  const ranged = languages.registerDocumentRangeSemanticTokensProvider(selector, {
    onDidChangeSemanticTokens: rangeChanges.event,
    provideDocumentRangeSemanticTokens: (doc, range, token) => provide(doc, token, range),
  }, rangeLegend);

  context.subscriptions.push(full, ranged, changes, rangeChanges,
    commands.registerCommand('test.changeSemanticTokens', () => {
      changed = !changed;
      changes.fire();
    }),
    commands.registerCommand('test.changeRangeSemanticTokens', () => {
      changed = !changed;
      rangeChanges.fire();
    }),
    commands.registerCommand('test.removeFullTokens', () => full.dispose()),
    commands.registerCommand('test.removeSemanticTokens', () => {
      full.dispose();
      ranged.dispose();
    }),
    commands.registerCommand('test.pauseSemanticTokens', () => {
      pause = true;
      return report('armed');
    }),
    commands.registerCommand('test.semanticApi', async () => {
      const uri = window.activeTextEditor.document.uri;
      const range = new Range(0, 14, 0, 19);
      const result = {};
      for (const kind of ['Document', 'DocumentRange']) {
        const id = 'vscode.provide' + kind + 'SemanticTokens';
        const args = kind === 'Document' ? [uri] : [uri, range];
        const legend = await commands.executeCommand(id + 'Legend', ...args);
        const tokens = await commands.executeCommand(id, ...args);
        if (!legend || !tokens) continue;
        result[kind] = {
          typed: legend instanceof SemanticTokensLegend && tokens instanceof SemanticTokens &&
            tokens.data instanceof Uint32Array,
          types: legend.tokenTypes, modifiers: legend.tokenModifiers, data: Array.from(tokens.data),
        };
      }
      const optional = await commands.executeCommand('vscode.provideDocumentRangeSemanticTokensLegend', uri);
      result.optional = optional?.tokenTypes;
      return report(result);
    }),
  );
};
