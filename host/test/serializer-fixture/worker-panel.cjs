const { Uri, ViewColumn, window } = require('vscode');

// Launch through the extension API so CSP, resource URLs and both directions
// of typed-array IPC are exercised by a real browser in the desktop probe.
module.exports = (context, closed) => {
  const assets = Uri.joinPath(context.extensionUri, 'assets');
  const panel = window.createWebviewPanel('test.worker', 'Worker', ViewColumn.One, {
    enableScripts: true, retainContextWhenHidden: true, localResourceRoots: [assets],
  });
  const { webview } = panel;
  const uri = path => JSON.stringify(webview.asWebviewUri(path).toString());
  const send = () => webview.postMessage(new Uint8Array([9, 40, 7, 8]).subarray(1, 3));
  const report = text => window.showInformationMessage('Worker panel ' + text);
  let revision = 0;
  function load() {
    revision++;
    webview.html = `<!doctype html>
      <meta http-equiv="Content-Security-Policy"
        content="default-src 'none'; script-src 'nonce-testWorker123'; connect-src ${webview.cspSource}; worker-src blob:">
      <script nonce="testWorker123">
        const api = acquireVsCodeApi();
        const reply = value => api.postMessage({ revision: ${revision}, ...value });
        const fail = error => reply({ error: String(error) });
        async function run() {
          const response = await fetch(${uri(Uri.joinPath(assets, 'count.js'))});
          if (!response.ok) throw new Error('Worker HTTP ' + response.status);
          const blocked = await fetch(${uri(Uri.joinPath(context.extensionUri, 'extension.cjs'))});
          if (blocked.status !== 404) throw new Error('Expected a blocked out-of-root script');
          const url = URL.createObjectURL(await response.blob());
          const worker = new Worker(url);
          URL.revokeObjectURL(url);
          worker.onerror = event => fail(event.message || 'Could not start worker');
          worker.onmessage = event => {
            if (event.data.jobs === 2) worker.terminate();
            reply(event.data);
          };
          addEventListener('message', ({ data }) => {
            worker.postMessage(data, [data.buffer]);
            if (data.buffer.byteLength) fail('Worker received a copy');
          });
          addEventListener('pagehide', () => {
            worker.terminate();
            // A departing page must not deliver a message into its successor.
            fail('Received stale message from outgoing document');
          }, { once: true });
          reply({ ready: true });
        }
        run().catch(fail);
      </script>`;
  }
  panel.onDidDispose(() => {
    closed();
    report('disposed');
  });
  webview.onDidReceiveMessage(({ revision: from, ready, jobs, data, error }) => {
    if (error || from !== revision) return report('failed ' + (error || 'stale reply'));
    if (ready) return send();
    if (!(data instanceof Uint8Array) || data.byteOffset !== 1 || data.length !== 2 ||
        data[0] !== 40 + jobs || data[1] !== 7) return report('failed transfer');
    report('page ' + revision + ' job ' + jobs);
    if (revision === 1 && jobs === 2) load();
  });
  context.subscriptions.push(panel);
  load();
  return send;
};
