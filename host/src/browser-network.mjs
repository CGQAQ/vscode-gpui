import { createHash, randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { Socket } from 'node:net';
import { connect as secure } from 'node:tls';
import { VSBuffer } from 'vs/base/common/buffer.js';
import { localProgressId } from './ui-native.mjs';
import { parseEndpoint } from './loopback.mjs';
import { say } from './words.mjs';

const loopback = '127.0.0.1';
const title = 'Verify Browser Connection';
const denied = () => new Error('Browser connection unavailable.');

// Never relay a body, a second response, or an unbounded stream. Both legs
// have exactly one header per turn, with no pipelining or redirects.
async function header(socket) {
  const bytes = Buffer.alloc(16 * 1024);
  let size = 0;
  for await (const chunk of socket.iterator({ destroyOnReturn: false })) {
    const start = Math.max(0, size - 3);
    size += chunk.copy(bytes, size);
    const end = bytes.indexOf('\r\n\r\n', start);
    if (end !== -1) return bytes.subarray(0, end + 4);
    if (size === bytes.length) break;
  }
  throw denied();
}

function status(header) {
  const [line, ...fields] = header.toString('latin1', 0, header.length - 4).split('\r\n');
  const match = /^HTTP\/1\.[01] ([2-5]\d\d)(?: [^\x00-\x1f\x7f]*)?$/.exec(line);
  if (!match || fields.some(field => !/^[!#$%&'*+.^_a-zA-Z0-9|~-]+:[^\x00-\x08\x0a-\x1f\x7f]*$/.test(field))) throw denied();
  return Number(match[1]);
}

async function connect(socket, port, signal) {
  socket.on('error', () => socket.destroy());
  socket.connect(port, loopback);
  await once(socket, 'connect', { signal });
}

// Connect directly to the pinned extension host's short-lived HTTPS proxy.
// No system proxy, cookies, certificate exceptions outside this socket, or
// browser navigation. Send credentials only after verifying the leaf pin.
async function inspect(job, info) {
  const { username, password } = info.credentials;
  if (info.host !== loopback || !Number.isInteger(info.port) || info.port < 1024 || info.port > 65535
      || !/^[a-f0-9]{32}$/.test(username) || !/^[a-f0-9]{64}$/.test(password)) throw denied();
  const signal = job.abort.signal;
  await connect(job.client = new Socket(), info.port, signal);
  const client = job.client = secure({ socket: job.client, minVersion: 'TLSv1.2', rejectUnauthorized: false });
  client.on('error', () => client.destroy());
  await once(client, 'secureConnect', { signal });
  const digest = createHash('sha256').update(client.getPeerCertificate().raw).digest('base64');
  if (info.certFingerprint !== 'sha256/' + digest || !job.live()) throw denied();
  const auth = Buffer.from(username + ':' + password).toString('base64');
  client.write('CONNECT ' + job.target + ' HTTP/1.1\r\nHost: ' + job.target + '\r\nProxy-Authorization: Basic ' + auth + '\r\n\r\n');
  if ((await header(client)).toString() !== 'HTTP/1.1 200 Connection Established\r\n\r\n' || !job.live()) throw denied();
  client.write(job.request);
  const code = status(await header(client));
  client.end();
  await job.closed.promise;
  return code;
}

export function createBrowserNetwork({ ext, trusted, ui }) {
  const api = ext.ExtHostBrowserTunnelProxy;
  const progress = ui.services.MainThreadProgress;
  let active, sequence = 0;

  function disconnect(job) {
    job.upstream?.destroy();
    job.upstream = undefined;
    job.written.resolve();
    job.closed.resolve();
  }

  function connection(id) {
    if (active?.id === id && active?.upstream && active.live()) return active;
  }

  // Each explicit review issues one authority for one built-in forward.
  // The normal browser proxy still performs its own TLS, authentication,
  // CONNECT parsing, stream backpressure, half-close and disposal.
  const service = {
    async $openNetworkConnection(authority, host, port) {
      const job = active;
      if (!job || authority !== job.authority || host !== loopback || port !== job.port
          || job.claimed || !job.live()) throw denied();
      job.claimed = true;
      if (!await trusted() || !job.live()) throw denied();
      const socket = job.upstream = new Socket({ allowHalfOpen: true });
      await connect(socket, job.port, job.abort.signal);
      if (!job.live()) throw denied();
      return job.id;
    },
    async $writeNetworkConnection(id, data) {
      const job = connection(id);
      if (!job || job.ending || !(data instanceof VSBuffer) || !data.byteLength
          || !job.request.subarray(job.offset, job.offset + data.byteLength).equals(data.buffer)) throw denied();
      // TLS may split writes. Stage until the entire fixed request matches
      // so no prefix, extra bytes, or proxy credentials can be forwarded.
      job.offset += data.byteLength;
      if (job.offset !== job.request.length) return;
      if (!await trusted() || !connection(id)) throw denied();
      await new Promise((resolve, reject) => job.upstream.write(job.request, error => error ? reject(denied()) : resolve()));
      job.written.resolve();
    },
    async $readNetworkConnection(id) {
      const job = connection(id);
      if (!job || job.read) return;
      job.read = true;
      await job.written.promise;
      if (!connection(id)) return;
      const bytes = await header(job.upstream);
      if (connection(id)) return VSBuffer.wrap(bytes);
    },
    async $endNetworkConnection(id) {
      const job = connection(id);
      if (!job || job.ending) return;
      job.ending = true;
      await new Promise(resolve => job.upstream.end(resolve));
    },
    $closeNetworkConnection(id) {
      if (active?.id !== id || !active?.upstream) return;
      disconnect(active);
    },
  };

  async function verify(item, source, live) {
    const target = item.dto.localAddress;
    const endpoint = parseEndpoint(target);
    const current = () => !source.token.isCancellationRequested && live();
    if (endpoint?.host !== loopback || endpoint.port < 1024 || target !== loopback + ':' + endpoint.port
        || !current() || !await trusted() || !current()) throw denied();
    const detail = 'Test ' + target + ' → ' + item.key + ' through a temporary authenticated loopback proxy.\n'
      + 'Send one HTTP HEAD / request. No cookies, sign-in or redirects. Only the status code is shown.';
    const choice = await ui.modalMessage('warn', title + '?', detail, [
      { handle: 0, title: say('Cancel'), isCloseAffordance: true }, { handle: 1, title: 'Verify Once' },
    ], source.token);
    if (choice !== 1 || !current()) return;
    if (!await trusted() || !current()) throw denied();

    const job = active = {
      id: ++sequence, authority: 'local-port+' + randomUUID(), target, port: endpoint.port,
      request: Buffer.from('HEAD / HTTP/1.1\r\nHost: ' + target + '\r\nConnection: close\r\n\r\n'),
      offset: 0, progress: localProgressId(), source, abort: new AbortController(),
      written: Promise.withResolvers(), closed: Promise.withResolvers(),
      live: () => active === job && !job.abort.signal.aborted && current(),
    };
    const close = () => {
      job.abort.abort();
      job.client?.destroy();
      disconnect(job);
    };
    const cancellation = source.token.onCancellationRequested(close);
    const deadline = setTimeout(close, 5000);
    // Workspace edits cancel the token. Also notice replacement of a
    // trusted root on disk while the developer server is still responding.
    let checking = false;
    const revalidate = setInterval(async () => {
      if (checking || !job.live()) return;
      checking = true;
      try { if (!await trusted()) close(); }
      catch { close(); }
      finally { checking = false; }
    }, 500);
    progress.$startProgress(job.progress, { title, cancellable: true });
    try {
      // Let acquisition settle before release even if cancelled during
      // startup, so disposal cannot race the proxy's asynchronous listen.
      const info = await api.$acquireNetworkProxy(job.authority);
      if (!job.live()) throw denied();
      const code = await inspect(job, info);
      if (!job.live() || !await trusted() || !job.live()) throw denied();
      return 'Browser connection verified at ' + target + ' · HTTP ' + code
        + (code >= 300 && code < 400 ? ' (redirect not followed)' : '');
    } catch {
      throw new Error('Could not verify an HTTP response at ' + target + '.');
    } finally {
      if (active === job) active = undefined;
      clearTimeout(deadline);
      clearInterval(revalidate);
      cancellation.dispose();
      close();
      try { await api.$releaseNetworkProxy(job.authority); }
      finally { progress.$progressEnd(job.progress); }
    }
  }

  return { service, verify, cancelProgress(id) {
    if (!active || active.progress !== id) return false;
    active.source.cancel();
    return true;
  } };
}
