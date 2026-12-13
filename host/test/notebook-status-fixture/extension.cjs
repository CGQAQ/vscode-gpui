const v = require('vscode');
exports.activate = context => {
  const report = value => v.window.showInformationMessage(JSON.stringify(value));
  const register = (name, fn) => context.subscriptions.push(v.commands.registerCommand('cellStatus.' + name, fn));
  const { Left, Right } = v.NotebookCellStatusBarAlignment;
  const item = (text, side, priority, command, tooltip) =>
    Object.assign(new v.NotebookCellStatusBarItem(text, side), { priority, command, tooltip });
  const emitter = new v.EventEmitter();
  const waiting = [], calls = [];
  const secret = { key: Symbol('private') };
  let generation = 0, delay = false, lazy = false, wildcard;
  const provider = v.notebooks.registerNotebookCellStatusBarItemProvider('gpui.text-notebook', {
    onDidChangeCellStatusBarItems: emitter.event,
    async provideCellStatusBarItems(cell, token) {
      const { index } = cell;
      calls.push(index);
      const version = generation;
      if (delay) {
        const ready = new Promise(resolve => waiting.push(resolve));
        token.onCancellationRequested(() => report(['cancelled', index]));
        report(['waiting', index]);
        await ready;
      }
      return [
        item('v' + version + '\n' + cell.document.getText(), Left, 0),
        item('Private', Right, 10, { title: 'Opaque', command: 'cellStatus.opaque', arguments: [secret, cell, version] }, 'Use cached data'),
        item('$(search) Inspect', Left, 20, lazy ? 'lazy.run' : 'cellStatus.inspect', 'Inspect this cell'),
        item('Outputs ' + cell.outputs.length, Right, 1),
      ];
    },
  });
  const wrong = v.notebooks.registerNotebookCellStatusBarItemProvider('other', {
    provideCellStatusBarItems() { return item('Wrong notebook', Left, 100); },
  });
  context.subscriptions.push(provider, wrong, emitter);
  register('inspect', cell => report(['inspect', cell.index, cell === cell.notebook.cellAt(cell.index)]));
  register('opaque', (obj, cell, version) => report(['opaque', obj === secret, cell.index, version]));
  register('refresh', () => { generation++; delay = false; emitter.fire(); });
  register('lazy', () => { lazy = true; emitter.fire(); });
  register('delay', () => { delay = true; emitter.fire(); });
  register('release', () => { for (const done of waiting.splice(0)) done(); });
  register('dispose', () => provider.dispose());
  register('wildcard', () => {
    wildcard = v.notebooks.registerNotebookCellStatusBarItemProvider('*', {
      provideCellStatusBarItems(cell) { return item('Any ' + cell.index, Left, 5); },
    });
    context.subscriptions.push(wildcard);
  });
  register('removeWildcard', () => wildcard.dispose());
  register('stats', () => report({ calls: calls.splice(0), ranges: v.window.activeNotebookEditor?.visibleRanges.map(r => [r.start, r.end]) }));
  register('done', () => report('done'));
};
