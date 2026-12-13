const { commands, window, Uri } = require('vscode');

exports.activate = context => {
  const channel = window.createOutputChannel('Insets');
  const register = (name, fn) => context.subscriptions.push(commands.registerCommand('test.inset.' + name, fn));
  const report = value => window.showInformationMessage(JSON.stringify(value));
  let inset, disposed = 0;
  context.subscriptions.push(channel);
  register('create', (column, line = 1, height = 4, enableScripts = true) => {
    const editor = column ? window.visibleTextEditors.find(e => e.viewColumn === column) : window.activeTextEditor;
    const item = window.createWebviewTextEditorInset(editor, line, height, { enableScripts });
    inset = item;
    const webview = item.webview;
    const image = webview.asWebviewUri(Uri.joinPath(context.extensionUri, 'image.svg'));
    context.subscriptions.push(item, item.onDidDispose(() => {
      disposed++;
      channel.appendLine('disposed');
    }), webview.onDidReceiveMessage(async message => {
      if (message === 'ready') {
        const sent = await webview.postMessage({ greeting: 'hello' });
        channel.appendLine('delivered ' + sent);
      } else {
        channel.appendLine('received ' + JSON.stringify(message));
      }
    }));
    webview.html = `<!doctype html><html><head>
      <meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src ${webview.cspSource}; script-src 'nonce-test';">
      </head><body><img width="18" src="${image}"><strong>Editor inset on line ${line + 1}</strong>
      <script nonce="test">
        const vscode = acquireVsCodeApi();
        window.addEventListener('message', event => vscode.postMessage({ echo: event.data.greeting }));
        window.addEventListener('load', () => {
          const observer = new ResizeObserver(() => {
            if (innerWidth <= 200 || innerHeight < 40 || innerHeight > 120) return;
            const label = document.querySelector('strong').getBoundingClientRect();
            const image = document.images[0];
            if (label.width && label.bottom <= innerHeight && image.naturalWidth) {
              observer.disconnect();
              vscode.postMessage('layout and asset ready');
            }
          });
          observer.observe(document.documentElement);
        });
        vscode.postMessage('ready');
      </script></body></html>`;
  });
  register('options', enableScripts => {
    inset.webview.options = { enableScripts, localResourceRoots: [Uri.parse('fake:/blocked')] };
  });
  register('html', html => { inset.webview.html = html; });
  register('post', async message => report(await inset.webview.postMessage(message)));
  register('dispose', () => { inset.dispose(); inset.dispose(); });
  register('count', () => report(disposed));
};
