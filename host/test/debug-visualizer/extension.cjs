const { debug, commands, window, DebugVisualization, TreeItemCollapsibleState: State } = require('vscode');

exports.activate = context => {
  const tree = debug.registerDebugVisualizationTreeProvider('digits', {
    getTreeItem({ variable }) {
      return { label: 'Digits of ' + variable.name, description: variable.value, collapsibleState: State.Collapsed };
    },
    getChildren(item) {
      if (item.label === 'Decimal') return [{ label: 'Units', description: item.description, canEdit: true }];
      return [{ label: 'Decimal', description: item.description, collapsibleState: State.Expanded }];
    },
    editItem(item, value) { return { ...item, description: value }; },
  });
  const numbers = debug.registerDebugVisualizationProvider('numbers', {
    provideDebugVisualization({ session, frameId, threadId, variable, containerId }) {
      const inspect = new DebugVisualization('Inspect context');
      inspect.visualization = {
        title: 'Inspect context', command: 'digits.context',
        arguments: [{ active: session === debug.activeDebugSession, frameId, threadId, variable, containerId }],
      };
      return [new DebugVisualization('Digit tree'), inspect];
    },
    resolveDebugVisualization(item) {
      item.visualization = { treeId: 'digits' };
      return item;
    },
  });
  context.subscriptions.push(tree, numbers,
    debug.registerDebugVisualizationProvider('skip', {
      provideDebugVisualization() { throw new Error('Incorrect debug visualizer context'); },
    }),
    commands.registerCommand('digits.context', value => window.showInformationMessage(JSON.stringify(value))),
    commands.registerCommand('digits.removeTree', () => tree.dispose()),
    commands.registerCommand('digits.removeProvider', () => numbers.dispose()));
};
