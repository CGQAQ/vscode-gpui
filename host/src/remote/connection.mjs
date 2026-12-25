// The client of VS Code for its server on another computer.
import { createConnection } from 'node:net';
import { setUnexpectedErrorHandler } from 'vs/base/common/errors.js';
import { NodeSocket } from 'vs/base/parts/ipc/node/ipc.net.js';
import { DiskFileSystemProviderClient } from 'vs/platform/files/common/diskFileSystemProviderClient.js';
import { AbstractLogger } from 'vs/platform/log/common/log.js';
import { makeRawSocketHeaders } from 'vs/platform/remote/common/managedSocket.js';
import { connectRemoteAgentManagement } from 'vs/platform/remote/common/remoteAgentConnection.js';
import { RemoteConnectionType, WebSocketRemoteConnection } from 'vs/platform/remote/common/remoteAuthorityResolver.js';
import { RemoteSocketFactoryService } from 'vs/platform/remote/common/remoteSocketFactoryService.js';
import { AbstractSignService } from 'vs/platform/sign/common/abstractSignService.js';
import { RemoteExtensionEnvironmentChannelClient } from 'vs/workbench/services/remote/common/remoteAgentEnvironmentChannel.js';
import { OperatingSystem } from 'vs/base/common/platform.js';
import { checkResponse, keyOf, maxHeader } from './upgrade.mjs';

// In the order in which VS Code numbers them.
const events = ['lost', 'wait', 'running', 'failed', 'connected'];

class Log extends AbstractLogger {
  constructor(write) { super(); this.write = write; }
  trace() {}
  debug() {}
  info(text) { this.write('info', text); }
  warn(text) { this.write('warn', text); }
  error(text) { this.write('error', text?.stack ?? String(text)); }
  flush() {}
}

/** The same for a process with other work, which looks after its errors itself. */
export const quietLog = write => new Log(write);

/** `write` gets a level and a text for whatever VS Code has to tell. */
export function createLog(write) {
  const log = new Log(write);
  // Without this, a lost socket ends the process.
  setUnexpectedErrorHandler(error => log.error(error));
  return log;
}

/** Open builds have no key, and a server without one asks for no signature. */
class SignService extends AbstractSignService {
  async getValidator() { throw new Error('No key'); }
  async signValue() { throw new Error('No key'); }
}

/** VS Code tries again after errors like these, and gives up after others. */
const lost = text => Object.assign(new Error(text), { code: 'ECONNRESET', syscall: 'connect' });

// Unlike the one of VS Code, this notices a server that answers something
// else, or nothing at all.
const sockets = {
  supports: () => true,
  connect: ({ host, port, pipe }, path, query, label) => new Promise((resolve, reject) => {
    const request = makeRawSocketHeaders(path, query, label);
    const place = pipe ? 'behind the extension' : `at ${host}:${port}`;
    const socket = createConnection(pipe ? { path: pipe } : { host, port }, () => socket.write(request));
    if (!pipe) socket.setNoDelay(true);
    let head = Buffer.alloc(0);
    const end = error => {
      socket.off('data', data).off('error', failed).off('close', closed);
      if (!error) return resolve(new NodeSocket(socket, label));
      socket.on('error', () => {}).destroy();
      reject(error);
    };
    const failed = error => end(['read', 'write'].includes(error.syscall) ? lost(error.message) : error);
    const closed = () => end(lost(`The server ${place} closed the connection.`));
    const data = bytes => {
      head = Buffer.concat([head, bytes]);
      const length = head.indexOf('\r\n\r\n');
      if (length < 0 && head.length < maxHeader) return;
      if (length < 0 || !checkResponse(head.toString('latin1', 0, length), keyOf(request)))
        return end(new Error(`There is no server of VS Code ${place}.`));
      socket.pause();
      const rest = head.subarray(length + 4);
      if (rest.length) socket.unshift(rest);
      end();
      socket.resume();
    };
    socket.on('data', data).on('error', failed).on('close', closed);
  }),
};

/** `address` gives a host and a port, or a pipe, and a token again for each attempt. */
export function options(address, commit, logService) {
  const remoteSocketFactoryService = new RemoteSocketFactoryService();
  remoteSocketFactoryService.register(RemoteConnectionType.WebSocket, sockets);
  return { commit, quality: undefined, remoteSocketFactoryService, signService: new SignService(), logService, ipcLogger: null,
    addressProvider: { async getAddress() {
      const { host, port, pipe, token } = await address();
      return { connectTo: Object.assign(new WebSocketRemoteConnection(host, port), { pipe }), connectionToken: token };
    } } };
}

/** Say goodbye, as VS Code does when it closes a window. */
export function close(connection) {
  const { protocol } = connection, socket = protocol.getSocket();
  protocol.sendDisconnect();
  connection.dispose();
  protocol.dispose();
  socket.end();
}

/** Connect to the files of another computer. `changed` hears when the connection is lost and comes back. */
export async function connect(address, { authority, commit, log, changed = () => {} }) {
  const connection = await connectRemoteAgentManagement(options(address, commit, log), authority, 'renderer');
  connection.onDidStateChange(event => changed(events[event.type], event));
  const channel = name => connection.client.getChannel(name);
  const environment = await RemoteExtensionEnvironmentChannelClient.getEnvironmentData(
    channel('remoteextensionsenvironment'), authority, undefined);
  const files = new DiskFileSystemProviderClient(channel('remoteFilesystem'),
    { pathCaseSensitive: environment.os === OperatingSystem.Linux });
  /** What is installed there, with its texts in this language. */
  const scan = async language => {
    const scanner = channel('remoteExtensionsScanner');
    await scanner.call('whenExtensionsReady');
    return scanner.call('scanExtensions', [language, undefined, [], undefined, undefined]);
  };
  return { environment, files, scan, manage: channel('extensions'), terminals: channel('remoteterminal'), end: () => close(connection) };
}
