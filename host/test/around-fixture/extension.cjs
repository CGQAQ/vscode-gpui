// Says which commands of menus around an editor were called, and with what.
const { commands, Uri, window, workspace } = require('vscode');
const plain = value => value instanceof Uri ? (value.scheme === 'file' ? '' : value.scheme + ':') + value.path.split('/').at(-1)
  : Array.isArray(value) ? value.map(plain)
    : value && typeof value === 'object' ? Object.fromEntries(Object.entries(value).map(([key, value]) => [key, plain(value)]))
      : value;
const at = name => Uri.joinPath(workspace.workspaceFolders[0].uri, name);
let last;
exports.activate = context => {
  for (const name of ['run', 'debug', 'build', 'line', 'second', 'quote', 'link', 'accept', 'reject', 'restore', 'viewed', 'ignore']) {
    context.subscriptions.push(commands.registerCommand('around.' + name, (...args) => {
      last = args[0];
      window.showInformationMessage(JSON.stringify([name, ...plain(args)]));
    }));
  }
  const set = (name, value) => commands.executeCommand('setContext', 'around.' + name, value);
  context.subscriptions.push(
    commands.registerCommand('around.where', () => {
      const { scheme, authority, query } = last;
      window.showInformationMessage(JSON.stringify([scheme, authority, JSON.parse(query)]));
    }),
    commands.registerCommand('around.ask', () => set('asks', true)),
    commands.registerCommand('around.finish', () => set('done', true)),
    commands.registerCommand('around.diff', () => commands.executeCommand('vscode.diff', at('old.txt'), at('new.txt'), 'Two Texts')),
    commands.registerCommand('around.compare', () => {
      return commands.executeCommand('vscode.changes', 'Two Files', [
        [at('new.txt'), at('old.txt'), at('new.txt')],
        [at('new.log'), at('old.log'), at('new.log')],
      ]);
    }),
  );
};
