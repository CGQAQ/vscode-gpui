const { commands, languages, DocumentLink, Range, Uri, window } = require('vscode');
const report = value => window.showInformationMessage(JSON.stringify(value));
exports.activate = context => {
  let pause = false;
  const targets = new WeakMap();
  const provider = languages.registerDocumentLinkProvider({ scheme: 'file', language: 'plaintext' }, {
    provideDocumentLinks(doc) {
      const links = [];
      const text = doc.getText();
      // A wiki-style local file reference, resolved on the first click.
      for (const match of text.matchAll(/\[\[([^\]\r\n]+)\]\]/g)) {
        const start = match.index + 2;
        const link = new DocumentLink(new Range(doc.positionAt(start), doc.positionAt(start + match[1].length)));
        link.tooltip = 'Open reference';
        targets.set(link, Uri.joinPath(doc.uri, '..', match[1]).with({ fragment: 'L2,2-L2,5' }));
        links.push(link);
      }
      if (text.startsWith('😀')) {
        // Mid-surrogate and out-of-document ranges must never be clickable.
        links.push(new DocumentLink(new Range(0, 0, 0, 1), Uri.parse('file:///bad')));
        links.push(new DocumentLink(new Range(5, 1, 5, 4), Uri.parse('file:///bad')));
      }
      for (const [match, url] of [['https://replace.invalid', 'https://example.org/'], ['blocked', 'command:test.sideEffect']]) {
        const i = text.indexOf(match);
        if (i !== -1) links.push(new DocumentLink(new Range(doc.positionAt(i), doc.positionAt(i + match.length)), Uri.parse(url)));
      }
      return links.reverse();
    },
    resolveDocumentLink(link, token) {
      if (!targets.has(link)) throw new Error('Lost original DocumentLink');
      if (pause) return new Promise(resolve => {
        token.onCancellationRequested(() => {
          report('cancelled');
          resolve();
        });
        report('waiting');
      });
      link.target = targets.get(link);
      return link;
    },
  });
  context.subscriptions.push(provider,
    commands.registerCommand('test.pauseLinks', () => { pause = true; return report('armed'); }),
    commands.registerCommand('test.removeLinks', () => provider.dispose()),
    commands.registerCommand('test.openLink', () => commands.executeCommand('editor.action.openLink')),
    commands.registerCommand('test.openPlace', async place => {
      const uri = Uri.joinPath(window.activeTextEditor.document.uri, '../target.txt').with({ fragment: place });
      await commands.executeCommand('vscode.open', uri);
      const { start, end } = window.activeTextEditor.selection;
      report([start.line, start.character, end.line, end.character]);
    }),
    commands.registerCommand('test.linksApi', async count => {
      const items = await commands.executeCommand('vscode.executeLinkProvider', window.activeTextEditor.document.uri, count);
      return report(items.map(link => [link instanceof DocumentLink, link.range.start.character, link.target?.scheme, link.tooltip]));
    }));
};
