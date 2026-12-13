// In-memory resolver. No networking, processes or external resources.
const vscode = require('vscode');
const { createHash } = require('node:crypto');
exports.activate = context => {
  const actions = [];
  const report = value => vscode.window.showInformationMessage(JSON.stringify(value));
  let handle, resume;
  const resolver = {
    async resolve(authority, { resolveAttempt }) {
      const name = authority.split('+')[1];
      actions.push(['resolve', name, resolveAttempt]);
      if (name === 'bad') throw new Error('private-resolver-error');
      if (name === 'ordinary') return new vscode.ResolvedAuthority('invalid.test', 8080);
      const result = new vscode.ManagedResolvedAuthority(async () => {
        const data = new vscode.EventEmitter(), end = new vscode.EventEmitter(), close = new vscode.EventEmitter();
        actions.push('open');
        if (name === 'delay') await new Promise(resolve => { resume = resolve; report('opening'); });
        return {
          onDidReceiveMessage: data.event, onDidEnd: end.event, onDidClose: close.event,
          send(bytes) {
            const input = Buffer.from(bytes).toString();
            if (!input.includes('skipWebSocketFrames=true') || input.includes('private-value') ||
                !input.startsWith('GET ws://localhost/') || !input.endsWith('\r\n\r\n')) {
              throw new Error('unexpected upgrade request');
            }
            actions.push('send');
            if (name === 'wait') return report('waiting');
            if (name === 'half') return end.fire();
            if (name === 'close') return close.fire(new Error('private-connection-error'));
            if (name === 'oversize') return data.fire(new Uint8Array(16385));
            if (name === 'failed') throw new Error('private-write-error');
            const key = input.match(/Sec-WebSocket-Key: (.+)\r\n/)[1];
            const accept = createHash('sha1').update(key + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11').digest('base64');
            const status = name === 'reject' ? '200 OK' : '101 Switching Protocols';
            const reply = Buffer.from('HTTP/1.1 ' + status + '\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ' +
              (name === 'invalid' ? 'not-the-key' : accept) + '\r\n\r\n');
            data.fire(reply.subarray(0, 3));
            data.fire(reply.subarray(3, -1));
            data.fire(reply.subarray(-1));
          },
          drain() {
            actions.push('drain');
            if (name === 'stall') {
              end.fire();
              return new Promise(() => {});
            }
          },
          end() { actions.push('end'); end.fire(); data.dispose(); close.dispose(); end.dispose(); },
        };
      }, 'private-value');
      result.extensionHostEnv = { UNEXPECTED: 'private-value' };
      return result;
    },
    tunnelFactory() { actions.push('unexpected tunnel'); },
  };
  function register() {
    handle = vscode.workspace.registerRemoteAuthorityResolver('sample', resolver);
    context.subscriptions.push(handle);
  }
  register();
  context.subscriptions.push(vscode.commands.registerCommand('test.managed', async op => {
    if (op === 'resume') resume();
    if (op === 'replace') register();
    if (op === 'dispose') handle.dispose();
    if (op === 'extension') await vscode.commands.executeCommand('workbench.action.remote.checkManagedConnection');
    report(actions.splice(0));
  }));
};
