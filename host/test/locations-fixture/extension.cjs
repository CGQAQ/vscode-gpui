const { commands, languages, window, workspace, Uri, Position, Range, Location } = require('vscode');

exports.activate = context => {
  const folder = workspace.workspaceFolders[0].uri;
  const place = (name, line, from = 0) => new Location(Uri.joinPath(folder, name), new Range(line, from, line, from + 3));
  const remote = new Location(Uri.parse('remote:/c.txt'), new Range(0, 0, 0, 1));
  const run = (name, id, ...args) => commands.registerCommand('locations.' + name, async () => {
    try {
      await commands.executeCommand('editor.action.' + id, ...args);
      window.showInformationMessage(JSON.stringify('done'));
    } catch (error) {
      window.showInformationMessage(JSON.stringify(error.message));
    }
  });
  const file = Uri.joinPath(folder, 'a.txt');
  const at = new Position(1, 2);
  const places = [place('b.txt', 4), place('b.txt', 2, 1), remote, place('a.txt', 7), place('b.txt', 4)];
  context.subscriptions.push(
    languages.registerDefinitionProvider('plaintext', { provideDefinition: () => places }),
    languages.registerReferenceProvider('plaintext', {
      provideReferences: (doc, position, { includeDeclaration }) => {
        const uses = Array.from({ length: position.line + 1 }, (_, line) => place('b.txt', line));
        return includeDeclaration ? [place('a.txt', 0), ...uses] : uses;
      },
    }),
    run('show', 'showReferences', file, at, places),
    run('peek', 'peekLocations', file, at, [], 'goto'),
    run('go', 'goToLocations', file, at, places.slice(0, 1), 'gotoAndPeek', 'Nothing here'),
    run('goPeek', 'goToLocations', file, at, places, undefined, undefined, true),
    run('find', 'findReferences', file, at),
    run('remote', 'showReferences', remote.uri, at, places),
    run('wrong', 'showReferences', file, at, 'places'),
    languages.registerTypeDefinitionProvider('plaintext', {
      provideTypeDefinition: (_, __, token) => new Promise(done => {
        window.showInformationMessage(JSON.stringify('looks'));
        token.onCancellationRequested(() => {
          window.showInformationMessage(JSON.stringify('stopped'));
          done(places);
        });
      }),
    }),
    commands.registerCommand('locations.results', async () => {
      const text = await commands.executeCommand('search.action.getSearchResults');
      window.showInformationMessage(JSON.stringify(text ?? 'none'));
    }),
  );
};
