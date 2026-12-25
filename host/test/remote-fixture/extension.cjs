// Opens folders of "another computer": a server that this extension starts
// here. test+managed passes the bytes through the extension.
const vscode = require('vscode');
const { createConnection } = require('node:net');
const { startServer } = require('./server.cjs');

let server;

function managed({ host, port, token }) {
  return new vscode.ManagedResolvedAuthority(() => new Promise((resolve, reject) => {
    const data = new vscode.EventEmitter(), close = new vscode.EventEmitter(), end = new vscode.EventEmitter();
    const socket = createConnection({ host, port }, () => resolve({
      onDidReceiveMessage: data.event, onDidClose: close.event, onDidEnd: end.event,
      send: bytes => { socket.write(bytes); },
      drain: () => new Promise(done => { if (socket.writableNeedDrain) socket.once('drain', done); else done(); }),
      end: () => { socket.end(); },
    }));
    let failed;
    socket.on('data', bytes => data.fire(bytes));
    socket.on('end', () => end.fire());
    socket.on('error', error => { failed = error; reject(error); });
    socket.on('close', () => close.fire(failed));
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
  context.subscriptions.push(vscode.workspace.registerRemoteAuthorityResolver('test', {
    async resolve(authority) {
      server ??= startServer({ server: process.env.CODE_GPUI_TEST_SERVER, dir: process.env.CODE_GPUI_TEST_THERE });
      const running = await server;
      return authority === 'test+managed' ? managed(running) : new vscode.ResolvedAuthority(running.host, running.port, running.token);
    },
  }));
};
exports.deactivate = async () => (await server)?.stop();
