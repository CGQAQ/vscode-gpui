// Marks for a file, and for rows of a view that stand for no file.
const { commands, window, workspace, FileDecoration, ThemeColor, TreeItem, Uri } = require('vscode');

exports.activate = context => {
  const file = Uri.joinPath(workspace.workspaceFolders[0].uri, 'src/one.txt');
  const shelf = Uri.parse('memo:/shelf'), book = Uri.parse('memo:/shelf/book');
  const mark = (badge, tooltip, color) => {
    const decoration = new FileDecoration(badge, tooltip, new ThemeColor(color));
    decoration.propagate = badge === 'B';
    return decoration;
  };
  const provider = window.registerFileDecorationProvider({
    provideFileDecoration(uri) {
      if (uri.toString() === file.toString()) return mark('2', 'Two notes', 'charts.purple');
      if (uri.toString() === book.toString()) return mark('B', 'Borrowed', 'charts.orange');
    },
  });
  const item = (uri, label, state) => Object.assign(new TreeItem(uri, state), { label });
  context.subscriptions.push(provider, commands.registerCommand('marks.stop', () => provider.dispose()),
    window.createTreeView('marks.shelf', {
      treeDataProvider: {
        getChildren: parent => parent ? [book] : [shelf, file],
        getTreeItem: uri => uri === shelf ? item(uri, 'All books', 2) : item(uri, uri === book ? 'A book' : 'One'),
      },
    }));
};
