import { createHash, randomUUID } from 'node:crypto';
import { VSBuffer } from 'vs/base/common/buffer.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { raceCancellationError } from 'vs/base/common/async.js';
import { RemoteAuthorities } from 'vs/base/common/network.js';
import { makeRawSocketHeaders } from 'vs/platform/remote/common/managedSocket.js';
import { RemoteConnectionType } from 'vs/platform/remote/common/remoteAuthorityResolver.js';
import { approveResolver, releaseResolver, resolverOptions } from './managed-resolvers.mjs';
import { localProgressId } from './ui-native.mjs';

export const checkManaged = 'workbench.action.remote.checkManagedConnection';
const title = 'Check Managed Connection';
const maxHeader = 16 * 1024;

// A provider returning arbitrary bytes, a login page or a cached upgrade does
// not establish that a live transport to a compatible server is available.
function checkResponse(header, key) {
  const [status, ...lines] = header.split('\r\n');
  if (!/^HTTP\/1\.1 101(?: |$)/.test(status)) return false;
  const fields = new Map();
  for (const line of lines) {
    const colon = line.indexOf(':');
    const name = line.slice(0, colon).toLowerCase();
    if (colon < 1 || fields.has(name)) return false;
    fields.set(name, line.slice(colon + 1).trim());
  }
  const expected = createHash('sha1').update(key + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11').digest('base64');
  return fields.get('upgrade')?.toLowerCase() === 'websocket' &&
    fields.get('connection')?.toLowerCase().split(/\s*,\s*/).includes('upgrade') &&
    fields.get('sec-websocket-accept') === expected;
}

function receiver(key) {
  const ready = Promise.withResolvers();
  const failed = Promise.withResolvers();
  const bytes = Buffer.alloc(maxHeader);
  let length = 0, done = false;
  function finish(ok) {
    if (done) return;
    done = true;
    ready.resolve(ok);
    if (!ok) failed.resolve(false);
  }
  return {
    drained: drain => Promise.race([
      failed.promise,
      Promise.all([ready.promise, drain]).then(([ok]) => ok),
    ]),
    fail: () => failed.resolve(false),
    data(chunk) {
      if (done) return;
      if (!(chunk instanceof Uint8Array)) return finish(false);
      const count = Math.min(maxHeader - length, chunk.byteLength);
      bytes.set(chunk.subarray(0, count), length);
      const start = Math.max(length - 3, 0);
      length += count;
      const end = bytes.subarray(0, length).indexOf('\r\n\r\n', start, 'ascii');
      if (end >= 0) finish(checkResponse(bytes.toString('latin1', 0, end), key));
      else if (length === maxHeader) finish(false);
    },
  };
}

export function createManagedSockets({ ext, extensions, request, ui, send, trusted }) {
  const api = ext.ExtHostManagedSockets;
  const progress = ui.services.MainThreadProgress;
  let next = 0, pending;
  const notify = (text, level = 'warn') => send({ type: 'message', level, text });
  const active = id => Number.isSafeInteger(id) && pending?.socket === id ? pending.receiver : undefined;
  const service = {
    $registerSocketFactory(id) {
      if (pending?.attempt === id && !pending.source.token.isCancellationRequested) pending.factory = id;
    },
    $unregisterSocketFactory(id) {
      if (pending?.factory === id) {
        pending.factory = undefined;
        pending.cancel();
      }
    },
    $onDidManagedSocketHaveData(id, data) { active(id)?.data(data.buffer); },
    $onDidManagedSocketClose(id) { active(id)?.fail(); },
    $onDidManagedSocketEnd(id) { active(id)?.fail(); },
  };

  async function run() {
    pending?.cancel();
    const source = new CancellationTokenSource();
    const job = pending = { source, cancel: () => source.cancel() };
    const { token } = source;
    const wait = promise => raceCancellationError(promise, token);
    let timeout;
    try {
      const options = resolverOptions(extensions);
      if (!options.length) return notify('No extension declares a remote authority resolver.');
      let provider = options[0];
      if (options.length > 1) {
        const selected = await request({ type: 'pick', title, placeholder: 'Choose a remote resolver',
          items: options.map(({ prefix, owner }, handle) => ({ handle, label: prefix, description: owner })),
          options: { matchDescription: true },
        }, token);
        if (!selected.ok || !Number.isInteger(selected.value) || !(provider = options[selected.value])) return;
      }
      const { owner, prefix } = provider;
      const input = await request({ type: 'pick', title, placeholder: 'Enter a target name for ' + prefix + ' (' + owner + ')',
        options: {} }, token);
      if (!input.ok || token.isCancellationRequested) return;
      const name = typeof input.value === 'string' ? input.value.trim() : '';
      if (!/^[a-zA-Z0-9][a-zA-Z0-9._-]{0,254}$/.test(name))
        return notify('Enter one target name using letters, digits, dots, underscores or hyphens.');
      const authority = prefix + '+' + name;
      const result = await ui.modalMessage('warn', 'Check this managed connection?',
        ['Resolver ' + owner, 'Target ' + authority,
          'The extension may start a process or contact this target. The workbench will check the connection and close it without opening a remote workspace.'].join('\n'),
        [{ handle: 0, title: 'Cancel', isCloseAffordance: true }, { handle: 1, title: 'Check Once' }], token);
      if (result !== 1 || token.isCancellationRequested) return;
      if (!await wait(trusted())) return notify('Workspace trust changed. Reopen the folder before checking a connection.');
      Object.assign(job, { owner, prefix, authority, attempt: ++next, progress: localProgressId() });
      progress.$startProgress(job.progress, { title: title + ' · ' + owner, cancellable: true });
      timeout = setTimeout(() => {
        if (pending !== job) return;
        notify('The managed connection check timed out.');
        job.cancel();
      }, 20000);
      const start = performance.now();
      approveResolver(job);
      const resolved = await wait(ext.ExtHostExtensionService.$resolveAuthority(authority, job.attempt));
      const endpoint = resolved?.value?.authority;
      if (resolved?.type !== 'ok' || endpoint?.authority !== authority ||
          endpoint.connectTo?.type !== RemoteConnectionType.Managed || endpoint.connectTo.id !== job.attempt ||
          job.factory !== job.attempt) return notify('The selected extension did not resolve a managed connection.');
      const header = makeRawSocketHeaders(RemoteAuthorities.getServerRootPath(),
        'reconnectionToken=' + randomUUID() + '&reconnection=false', title);
      const key = header.match(/Sec-WebSocket-Key: (.+)\r\n/)[1];
      job.receiver = receiver(key);
      if (!await wait(trusted())) return notify('Workspace trust changed before connecting.');
      job.socket = await wait(api.$openRemoteSocket(job.factory));
      if (token.isCancellationRequested) return;
      await wait(api.$remoteSocketWrite(job.socket, VSBuffer.fromString(header)));
      // A rejected upgrade must finish even when the provider never drains.
      const ok = await wait(job.receiver.drained(api.$remoteSocketDrain(job.socket)));
      if (!ok) return notify('The managed connection closed or returned an invalid upgrade.');
      notify('Managed connection verified by ' + owner + ' in ' + Math.round(performance.now() - start) + ' ms.', 'info');
    } catch {
      if (!token.isCancellationRequested) notify('The managed connection could not be checked.');
    } finally {
      clearTimeout(timeout);
      if (pending === job) pending = undefined;
      if (job.socket !== undefined) await api.$remoteSocketEnd(job.socket).catch(() => {});
      job.end?.();
      releaseResolver(job);
      if (job.progress !== undefined) progress.$progressEnd(job.progress);
      source.dispose();
    }
  }

  return {
    service, run,
    commands: extensions.some(e => !e.isBuiltin && e.enabledApiProposals?.includes('resolvers'))
      ? [{ id: checkManaged, title: 'Remote: ' + title + '...' }] : [],
    cancel: () => pending?.cancel(),
    cancelProgress(id) {
      if (!Number.isSafeInteger(id) || pending?.progress !== id) return false;
      pending.cancel();
      return true;
    },
  };
}
