// Pages with everything that they may have besides files: a server of this
// computer, files that exist only here, forms, and a state of their own.
const http = require('node:http');
const { commands, window, workspace, FileType, FileSystemError, StatusBarAlignment, Uri, ViewColumn } = require('vscode');

const picture = `<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60">
  <rect width="120" height="60" rx="8" fill="#3794ff"/><circle cx="60" cy="30" r="18" fill="#fff"/></svg>`;
const files = {
  '/pages/a b.svg': picture,
  '/pages/style.css': 'h1 { color: rgb(1, 128, 64) }',
  '/other/secret.svg': picture,
};
const never = () => { throw FileSystemError.NoPermissions(); };
const memory = {
  onDidChangeFile: () => ({ dispose() {} }), watch: () => ({ dispose() {} }),
  stat: ({ path }) => ({ type: FileType.File, ctime: 0, mtime: 0, size: files[path].length }),
  readFile({ path }) {
    if (!(path in files)) throw FileSystemError.FileNotFound();
    return Buffer.from(files[path]);
  },
  readDirectory: never, createDirectory: never, writeFile: never, delete: never, rename: never,
};

const script = function (port) {
  const api = acquireVsCodeApi();
  const say = text => {
    document.querySelector('pre').textContent += text + '\n';
    api.postMessage(text);
  };
  for (const image of document.images) {
    image.onload = () => say(image.id + ' ' + image.naturalWidth);
    image.onerror = () => say(image.id + ' missing');
    image.src = image.dataset.src;
  }
  const link = document.querySelector('link');
  const style = () => say('style ' + getComputedStyle(document.querySelector('h1')).color);
  if (link.sheet) style(); else link.onload = style;
  for (const host of ['localhost', '127.0.0.1']) {
    fetch('http://' + host + ':' + port + '/there?from=' + host).then(answer => answer.text()).then(say, error => say(host + ' ' + error));
  }
  let sent = false;
  const form = document.querySelector('form');
  form.addEventListener('submit', event => { event.preventDefault(); sent = true; });
  form.requestSubmit();
  setTimeout(() => say('form ' + sent), 100);
};

const kept = function () {
  const api = acquireVsCodeApi();
  const { count } = api.getState() ?? { count: 0 };
  document.body.append('Opened ' + (count + 1) + ' times');
  api.postMessage('had ' + count);
  api.setState({ count: count + 1 });
};

exports.activate = context => {
  const told = window.createStatusBarItem(StatusBarAlignment.Left);
  const all = [];
  const tell = text => {
    all.push(text);
    told.text = 'pages: ' + all.join('; ');
    told.show();
  };
  const server = http.createServer(({ url }, answer) => {
    answer.setHeader('Access-Control-Allow-Origin', '*');
    answer.end('served ' + url);
  });
  const ready = new Promise(done => server.listen(0, '127.0.0.1', () => done(server.address().port)));
  let panel;
  context.subscriptions.push(told, { dispose: () => server.close() },
    workspace.registerFileSystemProvider('memory', memory),
    commands.registerCommand('pages.open', async (enableForms, icon) => {
      all.length = 0;
      panel?.dispose();
      const root = Uri.parse('memory://some%20where/');
      panel = window.createWebviewPanel('pages.page', 'Page', ViewColumn.One, {
        enableScripts: true, enableForms,
        localResourceRoots: [Uri.joinPath(root, 'pages')],
        portMapping: [{ webviewPort: 3000, extensionHostPort: await ready }],
      });
      panel.iconPath = Uri.file(icon);
      panel.webview.onDidReceiveMessage(tell);
      const at = name => panel.webview.asWebviewUri(Uri.joinPath(root, name));
      panel.webview.html = `<!doctype html><link rel="stylesheet" href="${at('pages/style.css')}">
        <h1>Page</h1><p><img id="picture" data-src="${at('pages/a b.svg')}"> <img id="secret" data-src="${at('other/secret.svg')}"></p>
        <form action="https://example.invalid/"><input name="a" value="A field"> <button>Send</button></form>
        <pre></pre><script>(${script})(3000)</script>`;
    }),
    window.registerWebviewViewProvider('pages.view', { resolveWebviewView(view, { state }) {
      tell('resolved ' + (JSON.stringify(state) ?? 'nothing'));
      view.webview.options = { enableScripts: true };
      view.webview.onDidReceiveMessage(tell);
      view.webview.html = `<!doctype html><body><script>(${kept})()</script>`;
    } }),
  );
};
