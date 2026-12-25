// The extension host that VS Code's server starts on another computer. The
// workbench treats it like the ones of this computer, see `../apart/hosts.mjs`.
import { VSBuffer } from 'vs/base/common/buffer.js';
import { Emitter } from 'vs/base/common/event.js';
import { connectRemoteAgentExtensionHost } from 'vs/platform/remote/common/remoteAgentConnection.js';
import { createMessageOfType, isMessageOfType, MessageType } from 'vs/workbench/services/extensions/common/extensionHostProtocol.js';
import { RPCProtocol } from 'vs/workbench/services/extensions/common/rpcProtocol.js';
import { createPatience } from '../apart/patience.mjs';
import { SPAN } from '../apart/role.mjs';
import { options } from './connection.mjs';
import { createHandles } from './handles.mjs';

// As long as VS Code waits for the first message.
const READY = 60000;

/** Calls and answers get the handles that the other side knows. */
function translate(rpc, handles) {
  const known = new Map();
  const through = (service, target, change, answer = (_service, _method, reply) => reply) => new Proxy({}, {
    get(_, method) {
      const call = target[method];
      if (typeof method !== 'string' || typeof call !== 'function') return call;
      return (...args) => answer(service, method, target[method](...change(service, method, args)));
    },
  });
  return {
    getProxy(id) {
      if (!known.has(id.sid)) known.set(id.sid, through(id.sid, rpc.getProxy(id), handles.to, handles.answer));
      return known.get(id.sid);
    },
    set(id, service) { rpc.set(id, through(id.sid, service, handles.from)); },
  };
}

/** One more extension, which nobody here knows as one of the window. */
const added = ({ allExtensions, activationEvents, ...rest }, extension) => ({ ...rest, allExtensions: [...allExtensions, extension],
  activationEvents: { ...activationEvents, [extension.identifier.value]: extension.activationEvents } });

/** What the server says about itself takes the place of what is true here. */
function dataFor({ commit, version, environment, extension }, authority, init) {
  const { appRoot, globalStorageHome, workspaceStorageHome } = environment;
  return {
    ...init, ...extension && { extensions: added(init.extensions, extension) }, commit, version, parentPid: environment.pid, logsLocation: environment.extensionHostLogsPath,
    environment: { ...init.environment, appRoot, globalStorageHome, workspaceStorageHome },
    remote: { isRemote: true, authority, connectionData: null },
  };
}

/**
 * One more extension host, with the number `number`. What it shall hear waits
 * until `connect` has reached it. `address` says where the server listens.
 */
export function startThere(number, place, { name, authority, address, language, log, logger, ended }) {
  const received = new Emitter(), gone = Promise.withResolvers();
  let early = [], alive = true, stopping = false, connection, init, starting;
  const rpc = new RPCProtocol({ onMessage: received.event, send: packet => early ? early.push(packet) : connection.protocol.send(packet) }, null, null);
  const patience = createPatience(rpc, { name, log });

  const end = reason => {
    if (!alive) return;
    alive = false;
    early = [];
    rpc.dispose();
    patience.end();
    gone.resolve();
    if (!stopping) ended(reason);
  };

  /** Both sides tell each other who they are. After that, everything belongs to the calls. */
  function greet({ protocol }, server) {
    return new Promise((resolve, reject) => {
      const timer = setTimeout(reject, READY, new Error('The remote extension host took longer than 60s to send its ready message.'));
      protocol.onDidDispose(() => {
        clearTimeout(timer);
        reject(new Error('The remote extension host ended.'));
      });
      const listener = protocol.onMessage(message => {
        if (isMessageOfType(message, MessageType.Ready)) return void protocol.send(VSBuffer.fromString(JSON.stringify(dataFor(server, authority, init))));
        if (!isMessageOfType(message, MessageType.Initialized)) return;
        clearTimeout(timer);
        listener.dispose();
        protocol.onMessage(message => received.fire(message));
        resolve();
      });
    });
  }

  async function connect(server) {
    try {
      connection = await connectRemoteAgentExtensionHost(options(address, server.commit, logger), { language, env: {} });
      // The window can close while the way there is still long.
      if (!alive) return void disconnect();
      connection.protocol.onDidDispose(() => end('The connection was lost.'));
      await greet(connection, server);
    } catch (error) {
      return end(error?.message ?? String(error));
    }
    const packets = early;
    early = undefined;
    patience.heard();
    for (const packet of packets) connection.protocol.send(packet);
  }

  function disconnect() {
    const { protocol } = connection, socket = protocol.getSocket();
    protocol.send(createMessageOfType(MessageType.Terminate));
    protocol.sendDisconnect();
    connection.dispose();
    protocol.dispose();
    socket.end();
  }

  return {
    name, place, rpc: translate(rpc, createHandles(number * SPAN)), tell() {}, pid: undefined, gone: gone.promise,
    alive: () => alive,
    begun: patience.begun,
    wait: patience.wait,
    begin(data) { init = JSON.parse(data.init); },
    /** `server` has the `commit`, the `version` and the `environment` of the other side, and an `extension` of ours for it. */
    connect: server => starting ??= connect(server),
    stop() {
      stopping = true;
      if (!alive) return;
      if (connection) disconnect();
      end();
    },
  };
}
