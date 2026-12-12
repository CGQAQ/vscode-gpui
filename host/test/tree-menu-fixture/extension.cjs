const v = require('vscode');

exports.activate = context => {
  let revision = 0;
  const changed = new v.EventEmitter();
  function list() {
    return ['Build', 'Check', 'Group'].map((name, i) => ({
      name, kind: i === 2 ? 'group' : 'tool', revision,
    }));
  }
  let rows = list();
  const tree = v.window.createTreeView('tools.list', { treeDataProvider: {
    onDidChangeTreeData: changed.event,
    getChildren: () => rows,
    getTreeItem(node) {
      const item = new v.TreeItem(node.name);
      item.id = node.name;
      item.contextValue = node.kind;
      item.command = { command: 'tools.open', title: 'Open', arguments: [node] };
      return item;
    },
  } });
  context.subscriptions.push(tree, changed);
  const register = (name, fn) => context.subscriptions.push(v.commands.registerCommand('tools.' + name, fn));
  for (const name of ['edit', 'run', 'copy', 'inspect', 'favorite', 'focused', 'group', 'wrong', 'open']) {
    register(name, node => v.window.showInformationMessage(JSON.stringify([
      name, node?.name, rows.includes(node), node?.revision, tree.selection[0]?.name,
    ])));
  }
  register('lock', () => v.commands.executeCommand('setContext', 'tools.locked', true));
  register('replace', () => {
    revision++;
    rows = list();
    changed.fire(undefined);
  });
  register('dispose', () => tree.dispose());
  register('done', () => v.window.showInformationMessage(JSON.stringify('done')));
};
