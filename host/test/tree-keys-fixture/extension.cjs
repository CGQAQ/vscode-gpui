const v = require('vscode');

// Animals and plants, with a folder inside a folder.
const rows = {
  animals: ['birds', 'cat'], birds: ['robin', 'wren'], plants: ['oak'],
};
exports.activate = context => {
  const events = [];
  const changed = new v.EventEmitter();
  const tree = v.window.createTreeView('keys.list', {
    canSelectMany: true,
    treeDataProvider: {
      onDidChangeTreeData: changed.event,
      getChildren: node => node ? rows[node] : ['animals', 'notes', 'plants'],
      getTreeItem(node) {
        const state = v.TreeItemCollapsibleState;
        const item = new v.TreeItem(node, !rows[node] ? state.None : node === 'birds' ? state.Expanded : state.Collapsed);
        item.id = node;
        if (!rows[node]) item.command = { command: 'keys.open', title: 'Open', arguments: [node] };
        return item;
      },
    },
  });
  context.subscriptions.push(tree, changed,
    tree.onDidExpandElement(event => events.push('+' + event.element)),
    tree.onDidCollapseElement(event => events.push('-' + event.element)),
    tree.onDidChangeSelection(event => events.push('=' + event.selection.join())),
    v.commands.registerCommand('keys.open', node => { events.push('!' + node); }),
    v.commands.registerCommand('keys.refresh', () => changed.fire()),
    v.commands.registerCommand('keys.log', () => v.window.showInformationMessage(JSON.stringify(events.splice(0)))));
};
