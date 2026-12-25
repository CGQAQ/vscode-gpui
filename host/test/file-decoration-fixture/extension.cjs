const vscode = require('vscode');
const { commands, window, workspace, FileDecoration, ThemeColor, Uri, EventEmitter } = vscode;

exports.activate = context => {
  const root = workspace.workspaceFolders[0].uri;
  const changes = new EventEmitter();
  const values = new Map();
  let primary, extra, cancelled = 0;
  const register = (id, callback) => context.subscriptions.push(commands.registerCommand('decoration.' + id, callback));
  const report = value => window.showInformationMessage(JSON.stringify(value));
  const decorate = (badge, description) => {
    const result = new FileDecoration(badge, description, new ThemeColor('editorWarning.foreground'));
    result.propagate = true;
    return result;
  };
  context.subscriptions.push(changes);
  register('start', () => {
    primary = window.registerFileDecorationProvider({
      onDidChangeFileDecorations: changes.event,
      async provideFileDecoration(uri, token) {
        const name = uri.scheme === 'memo' ? uri.toString()
          : workspace.asRelativePath(uri, false).replaceAll('\\', '/');
        const badge = values.has(name) ? values.get(name) : /^(test.js|notes.txt)$/.test(name) ? 'D' : '';
        if (badge === 'slow') {
          const listener = token.onCancellationRequested(() => { cancelled++; });
          report('waiting');
          await new Promise(resolve => setTimeout(resolve, 180));
          listener.dispose();
          return decorate('X', 'Obsolete response');
        }
        if (badge) return decorate(badge, 'Review ' + name);
      },
    });
    context.subscriptions.push(primary);
  });
  register('extra', () => {
    extra = window.registerFileDecorationProvider({
      provideFileDecoration(uri) {
        if (workspace.asRelativePath(uri, false) === 'test.js') return new FileDecoration('2', 'Another provider');
      },
    });
    context.subscriptions.push(extra);
  });
  register('change', (name = 'notes.txt', value = 'A') => {
    if (name === 'stats') return report({ cancelled });
    if (name === 'reset') {
      values.clear();
      changes.fire(undefined);
    } else {
      values.set(name, value);
      changes.fire(name.startsWith('memo:') ? Uri.parse(name) : Uri.joinPath(root, name));
    }
  });
  register('stop', () => {
    if (extra) { extra.dispose(); extra = undefined; }
    else primary.dispose();
  });
};
