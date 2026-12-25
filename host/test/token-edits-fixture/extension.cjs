const { commands, languages, window, SemanticTokens, SemanticTokensEdit, SemanticTokensEdits, SemanticTokensLegend } = require('vscode');

// Every word is a token. A later answer replaces everything after the numbers
// that have stayed the same.
exports.activate = context => {
  const asked = [], sent = new Map();
  let count = 0, broken = false;
  const show = value => window.showInformationMessage(JSON.stringify(value));
  const numbers = doc => {
    let last = 0;
    return [...doc.getText().matchAll(/\w+/g)].flatMap(({ index, 0: word }) => {
      const delta = index - last;
      last = index;
      return [0, delta, word.length, 0, 0];
    });
  };
  const keep = data => {
    sent.set(String(++count), data);
    return String(count);
  };
  const legend = new SemanticTokensLegend(['string'], []);
  const provider = {
    provideDocumentSemanticTokens(doc) {
      asked.push('all');
      const data = numbers(doc);
      return new SemanticTokens(Uint32Array.from(data), keep(data));
    },
    provideDocumentSemanticTokensEdits(doc, id) {
      const old = sent.get(id), data = numbers(doc);
      asked.push('edits ' + id);
      if (broken) return new SemanticTokensEdits([new SemanticTokensEdit(999, 0, Uint32Array.of(1))], keep(data));
      let same = 0;
      while (same < old.length && old[same] === data[same]) same++;
      return new SemanticTokensEdits([new SemanticTokensEdit(same, old.length - same, Uint32Array.from(data.slice(same)))], keep(data));
    },
  };
  context.subscriptions.push(
    languages.registerDocumentSemanticTokensProvider('plaintext', provider, legend),
    commands.registerCommand('tokens.asked', () => show(asked.splice(0))),
    commands.registerCommand('tokens.break', () => { broken = true; }),
    commands.registerCommand('tokens.api', async () => {
      const { data } = await commands.executeCommand('vscode.provideDocumentSemanticTokens', window.activeTextEditor.document.uri);
      show([...data]);
    }),
  );
};
