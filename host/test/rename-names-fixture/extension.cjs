const vscode = require('vscode');

exports.activate = context => {
  const { languages, NewSymbolName: Name, NewSymbolNameTag: Tag, NewSymbolNameTriggerKind: Kind } = vscode;
  const report = data => vscode.window.showInformationMessage(JSON.stringify(data));
  const selector = { scheme: 'file', language: 'plaintext' };
  context.subscriptions.push(
    languages.registerRenameProvider(selector, {
      prepareRename(doc, pos) { return doc.getWordRangeAtPosition(pos); },
      provideRenameEdits(doc, pos, value, token) {
        const edits = new vscode.WorkspaceEdit();
        edits.replace(doc.uri, doc.getWordRangeAtPosition(pos), value);
        if (value === 'pauseEdits') {
          return new Promise(resolve => {
            token.onCancellationRequested(() => {
              report('edits cancelled');
              resolve(edits);
            });
            report('edits requested');
          });
        }
        return edits;
      },
    }),
    languages.registerNewSymbolNamesProvider(selector, {
      supportsAutomaticTriggerKind: Promise.resolve(true),
      provideNewSymbolNames(doc, range, kind, token) {
        const word = doc.getText(range);
        if (word === 'slow' && kind === Kind.Automatic) {
          return new Promise(resolve => {
            token.onCancellationRequested(() => {
              report('cancelled');
              resolve([new Name('stale')]);
            });
            report('pending');
          });
        }
        if (doc.isDirty && range.start.character > 0) {
          report([word, doc.version, range instanceof vscode.Range, range.start.character, kind]);
        }
        return [
          new Name('autoName', [Tag.AIGenerated]), new Name('autoName'), new Name(word),
          new Name('  '), new Name('bad\nname'), new Name('x'.repeat(1025)),
        ];
      },
    }),
    languages.registerNewSymbolNamesProvider(selector, {
      provideNewSymbolNames(_doc, _range, kind) {
        return kind === Kind.Invoke ? [new Name('manualName'), 'legacyName'] : [new Name('unexpected')];
      },
    }),
    languages.registerNewSymbolNamesProvider('python', {
      supportsAutomaticTriggerKind: true,
      provideNewSymbolNames() { return [new Name('wrongLanguage')]; },
    }),
  );
};
