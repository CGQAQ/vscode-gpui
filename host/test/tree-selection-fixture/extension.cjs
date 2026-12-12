const v = require('vscode');

exports.activate = context => {
  const rows = [...'ABCD'].map(name => ({ name }));
  const changed = new v.EventEmitter();
  const tree = v.window.createTreeView('multi.list', {
    canSelectMany: true,
    treeDataProvider: {
      onDidChangeTreeData: changed.event,
      getParent() {},
      getChildren: () => rows,
      getTreeItem(node) {
        const item = new v.TreeItem(node.name);
        item.id = node.name;
        item.contextValue = node.name === 'D' ? 'folder' : 'file';
        item.command = { command: 'multi.open', title: 'Open' };
        return item;
      },
    },
  });
  const name = node => rows.includes(node) ? node.name : '?';
  const names = nodes => nodes?.map(name).join('');
  const changes = [];
  let opens = 0;
  context.subscriptions.push(tree, changed,
    tree.onDidChangeSelection(event => changes.push(names(event.selection))));
  const register = (id, fn) => context.subscriptions.push(v.commands.registerCommand('multi.' + id, fn));
  const show = value => v.window.showInformationMessage(JSON.stringify(value));
  register('open', () => { opens++; });
  register('log', () => show(changes));
  register('remove', () => { rows.pop(); changed.fire(); });
  register('reveal', () => tree.reveal(rows[1]));
  for (const id of ['inspect', 'file', 'inline', 'focused', 'pair', 'save']) {
    register(id, (node, selection) => show([id, name(node), names(selection), names(tree.selection), changes.length, opens]));
  }
};
