const {
  commands, languages, window, workspace, Uri, Range, Location, SymbolInformation, SymbolKind,
} = require('vscode');

const report = value => window.showInformationMessage(JSON.stringify(value));
const wait = token => new Promise(resolve => {
  token.onCancellationRequested(() => {
    report('cancelled');
    resolve();
  });
  report('waiting');
});

exports.activate = context => {
  const root = workspace.workspaceFolders[0].uri;
  const file = Uri.joinPath(root, 'symbols.js');
  const remote = Uri.parse('mem:/other.js');
  const issued = new WeakSet();
  const eager = (name, uri = file) => new SymbolInformation(name, SymbolKind.Module, '',
    new Location(uri, new Range(0, 3, 0, 10)));
  const lazy = (name, uri = file) => {
    const item = new SymbolInformation(name, SymbolKind.Function, 'demo', new Location(uri, undefined));
    issued.add(item);
    return item;
  };
  const provider = languages.registerWorkspaceSymbolProvider({
    provideWorkspaceSymbols(query, token) {
      switch (query) {
        case 'wait': return wait(token);
        case 'slow': case 'gone': case 'blocked': return [lazy(query)];
        case 'moved': return [lazy(query, Uri.joinPath(root, 'test.js'))];
        case '': return [lazy('greet'), eager('Symbols'), eager('remote', remote)];
        case 'grt': case 'greet': return [lazy('greet')];
        default: return [];
      }
    },
    resolveWorkspaceSymbol(item, token) {
      if (!issued.has(item) || item.name === 'gone') return;
      if (item.name === 'slow') return wait(token);
      item.location = new Location(item.name === 'blocked' ? remote : file, new Range(1, 16, 1, 21));
      return item;
    },
  });
  const second = languages.registerWorkspaceSymbolProvider({
    provideWorkspaceSymbols(query) {
      if (!query || query === 'Symbols') return [eager('Symbols')];
      if (query === 'rank') return [eager('aRank'), eager('rank'), eager('unrelated')];
      if (query === 'large') return Array.from({ length: 510 }, (_, i) => eager('large' + i + 'x'.repeat(600)));
      return [];
    },
  });
  context.subscriptions.push(
    provider, second,
    commands.registerCommand('test.showAllSymbols', () => commands.executeCommand('workbench.action.showAllSymbols')),
    commands.registerCommand('test.workspaceSymbolApi', async () => {
      const results = await commands.executeCommand('vscode.executeWorkspaceSymbolProvider', '');
      return report(results.map(item => [
        item.name, item.kind, item instanceof SymbolInformation, item.location instanceof Location,
        item.location.uri.scheme, item.location.range?.start.character,
      ]));
    }),
    commands.registerCommand('test.disposeWorkspaceSymbols', () => {
      provider.dispose();
      second.dispose();
      return report('disposed');
    }),
  );
};
