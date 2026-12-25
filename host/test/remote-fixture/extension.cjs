// Opens folders of "another computer": a server that this extension starts
// here. test+managed passes the bytes through the extension.
const vscode = require('vscode');
const { createConnection } = require('node:net');
const { startServer } = require('./server.cjs');

let server, cut = false;
const sockets = new Set();
const { CODE_GPUI_TEST_SERVER, CODE_GPUI_TEST_THERE, CODE_GPUI_TEST_ADDRESS } = process.env;
function start() {
  if (!CODE_GPUI_TEST_ADDRESS) return startServer({ server: CODE_GPUI_TEST_SERVER, dir: CODE_GPUI_TEST_THERE });
  // Somebody else has started it, and it stays without this extension.
  const [port, token] = CODE_GPUI_TEST_ADDRESS.split(' ');
  return { host: '127.0.0.1', port: Number(port), token, stop() {} };
}
const running = () => server ??= start();

function managed({ host, port, token }) {
  return new vscode.ManagedResolvedAuthority(() => new Promise((resolve, reject) => {
    if (cut) return void reject(new Error('The line is cut.'));
    const data = new vscode.EventEmitter(), close = new vscode.EventEmitter(), end = new vscode.EventEmitter();
    const socket = createConnection({ host, port }, () => resolve({
      onDidReceiveMessage: data.event, onDidClose: close.event, onDidEnd: end.event,
      send: bytes => { socket.write(bytes); },
      drain: () => new Promise(done => { if (socket.writableNeedDrain) socket.once('drain', done); else done(); }),
      end: () => { socket.end(); },
    }));
    sockets.add(socket);
    let failed;
    socket.on('data', bytes => data.fire(bytes));
    socket.on('end', () => end.fire());
    socket.on('error', error => { failed = error; reject(error); });
    socket.on('close', () => { sockets.delete(socket); close.fire(failed); });
  }), token);
}

exports.activate = context => {
  const { workspace } = vscode, tell = (what, uris) => console.log(`${what} ${uris.join(' ')}`);
  context.subscriptions.push(
    workspace.onDidSaveTextDocument(doc => tell('saved', [doc.uri])),
    workspace.onDidCreateFiles(event => tell('created', event.files)),
    workspace.onDidDeleteFiles(event => tell('deleted', event.files)),
    workspace.onDidRenameFiles(event => tell('renamed', event.files.flatMap(file => [file.oldUri, file.newUri]))),
  );
  const command = (id, run) => context.subscriptions.push(vscode.commands.registerCommand('remote-test.' + id, run));
  command('other', () => vscode.commands.executeCommand('vscode.newWindow', { remoteAuthority: 'test+other', reuseWindow: true }));
  command('cut', () => { cut = true; for (const socket of sockets) socket.destroy(); });
  command('mend', () => { cut = false; });
  // The new server knows nothing of the connections of the old one.
  command('restart', async () => {
    const old = server;
    server = (async () => { await (await old)?.stop(); return start(); })();
    await server;
  });
  context.subscriptions.push(vscode.workspace.registerRemoteAuthorityResolver('test', {
    async resolve(authority) {
      const label = { label: '${path}', separator: '/', workspaceSuffix: 'Test: ' + authority.slice(5) };
      context.subscriptions.push(workspace.registerResourceLabelFormatter({ scheme: 'vscode-remote', authority, formatting: label }));
      const { NotAvailable } = vscode.RemoteAuthorityResolverError;
      // The second kind says that the user knows already.
      if (authority === 'test+off') throw NotAvailable('The box is off.');
      if (authority === 'test+told') throw NotAvailable('The box is off.', true);
      const { host, port, token } = await running();
      return authority === 'test+managed' ? managed({ host, port, token }) : new vscode.ResolvedAuthority(host, port, token);
    },
  }));
};
exports.deactivate = async () => (await server)?.stop();
