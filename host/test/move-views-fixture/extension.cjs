const v = require('vscode');

exports.activate = context => {
  let page, resolves = 0;
  const changes = [];
  const register = (id, fn) => context.subscriptions.push(v.commands.registerCommand(id, fn));
  const tree = id => {
    const view = v.window.createTreeView(id, { treeDataProvider: {
      getChildren: () => ['row'],
      getTreeItem: label => new v.TreeItem(label),
    } });
    context.subscriptions.push(view, view.onDidChangeVisibility(() => changes.push([id, view.visible])));
    return view;
  };
  const left = tree('move.tree'), other = tree('move.other');
  tree('move.hidden');
  context.subscriptions.push(v.window.registerWebviewViewProvider('move.page', {
    resolveWebviewView(view) {
      resolves++;
      page = view;
      view.webview.options = { enableScripts: true };
      view.onDidDispose(() => { page = undefined; });
      view.onDidChangeVisibility(() => changes.push(['move.page', view.visible]));
      view.webview.onDidReceiveMessage(message => v.window.showInformationMessage('Page counter ' + message.count));
      view.webview.html = `<h1>Live page</h1><p id="state">Waiting</p>
        <script>
          const api = acquireVsCodeApi();
          let count = 0;
          window.addEventListener('message', () => {
            document.querySelector('#state').textContent = 'Counter ' + ++count;
            api.postMessage({ count });
          });
          api.postMessage({ count });
        </script>`;
    },
  }, { webviewOptions: { retainContextWhenHidden: true } }));
  register('move.inspect', () => v.window.showInformationMessage(JSON.stringify({
    resolves, page: page?.visible, left: left.visible, other: other.visible, changes,
  })));
  register('move.hide', () => v.commands.executeCommand('setContext', 'fixture.hidePage', true));
  register('move.mutate', () => page.webview.postMessage({ increment: true }));
  register('move.treeAction', () => v.window.showInformationMessage('Tree action ' + left.visible));
  register('move.remove', () => left.dispose());
};
