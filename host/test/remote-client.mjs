// The client of VS Code for its server on another computer, for tests. It is
// bundled together with the server, see `build-server.mjs`.
import { VSBuffer } from 'vs/base/common/buffer.js';
import { isMessageOfType } from 'vs/workbench/services/extensions/common/extensionHostProtocol.js';
import { OperatingSystem } from 'vs/base/common/platform.js';
import { URI } from 'vs/base/common/uri.js';
import { connectRemoteAgentExtensionHost } from 'vs/platform/remote/common/remoteAgentConnection.js';
import { ExtHostContext, MainContext } from 'vs/workbench/api/common/extHost.protocol.js';
import * as remote from '../src/remote/connection.mjs';
import * as host from '../src/remote/host.mjs';

export { filesOf, fits } from '../src/remote/there.mjs';
export { OperatingSystem, URI, VSBuffer };
const READY = 1;

function createLog() {
  const lines = [];
  return Object.assign(remote.createLog((level, text) => lines.push(level + ' ' + text)), { lines });
}

export async function connect(address, { authority = 'test+plain', commit } = {}) {
  const log = createLog(), states = [];
  const connection = await remote.connect(address, { authority, commit, log, changed: state => states.push(state) });
  return {
    ...connection, log, states,
    /** The address of a path over there. */
    uri: path => URI.from({ scheme: 'vscode-remote', authority, path: URI.file(path).path }),
  };
}

/**
 * Run extensions over there. `serve` answers whatever they ask the workbench,
 * by the names of the service and the call.
 */
export async function startThere(address, server, { number, authority, init, serve }) {
  const log = createLog(), end = Promise.withResolvers();
  const there = host.startThere(number, {}, { name: 'There', authority, address, language: 'en', log: log.info.bind(log), logger: log, ended: end.resolve });
  for (const [name, id] of Object.entries(MainContext)) there.rpc.set(id, new Proxy({}, {
    get: (_, method) => typeof method === 'string' && method[0] === '$' ? (...args) => serve(name, method, args) : undefined,
  }));
  there.begin({ init: JSON.stringify(init) });
  const connected = there.connect(server);
  return { ...there, ext: name => there.rpc.getProxy(ExtHostContext[name]), log, connected, ended: end.promise, end: async () => { there.stop(); await there.gone; } };
}

/** Start an extension host over there, up to the moment when it waits for its data. */
export async function startHost(address, { commit } = {}) {
  const log = createLog();
  const connection = await connectRemoteAgentExtensionHost(remote.options(address, commit, log), { language: 'en', env: {} });
  await new Promise((resolve, reject) => {
    const timer = setTimeout(reject, 20000, new Error('No answer from the extension host'));
    connection.protocol.onMessage(message => {
      if (!isMessageOfType(message, READY)) return;
      clearTimeout(timer);
      resolve();
    });
  });
  return { log, end: () => remote.close(connection) };
}
