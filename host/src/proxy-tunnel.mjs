// The trusted workbench owns the proxy TLS connection and the system
// authentication exchange. The only socket visible here is the destination
// side of a single, already established CONNECT. No proxy header enters Node.
import { createRequire } from 'node:module';
import { Socket } from 'node:net';
import { connect as secure } from 'node:tls';

const require = createRequire(import.meta.resolve('@vscode/proxy-agent'));
const dns = /^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z][a-z0-9-]{0,62}$/;

export function retryRequest(input, init, origin) {
  try {
    // Reading init.headers can consume a one-shot iterator, including an
    // Authorization value intended for the original request. Leave all
    // custom init headers and streaming Request bodies alone.
    if ((init && 'headers' in Object(init)) || (input instanceof Request && input.body)) return;
    const target = new URL(origin);
    if (target.protocol !== 'https:' || !dns.test(target.hostname) || init?.body ||
        !['GET', 'HEAD'].includes(init?.method ?? input?.method ?? 'GET')) return;
    const request = new Request(input, init);
    if (!['GET', 'HEAD'].includes(request.method) || request.body || request.signal.aborted ||
        new URL(request.url).origin !== origin ||
        ['authorization', 'cookie', 'host', 'proxy-authorization'].some(name => request.headers.has(name))) return;
    return request;
  } catch { /* Unsupported Request shapes do not opt in. */ }
}

export async function retryThroughTunnel(fetch, request, lease) {
  try {
    return await dispatch(fetch, request, lease);
  } catch {
    lease.abort();
    throw new Error('The reviewed proxy connection ended.');
  }
}

async function dispatch(fetch, request, { path, nonce, signal, finish, abort }) {
  if (signal.aborted) throw new Error('Proxy approval expired.');
  const { Client } = require('undici');
  const target = new URL(request.url);
  const failed = () => new Error('The reviewed proxy connection ended.');
  let consumed = false;
  const dispatcher = new Client(target.origin, {
    pipelining: 0,
    connect(options, done) {
      if (consumed || signal.aborted || options.hostname !== target.hostname ||
          options.protocol !== 'https:' || Number(options.port || 443) !== Number(target.port || 443)) {
        done(failed(), null);
        return;
      }
      consumed = true;
      const socket = new Socket();
      let stream, settled = false;
      const timer = setTimeout(fail, 10000);
      function cleanup() {
        settled = true;
        clearTimeout(timer);
        signal.removeEventListener('abort', fail);
        socket.removeListener('error', fail);
        stream?.removeListener('error', fail);
      }
      function fail() {
        if (settled) return;
        cleanup();
        socket.destroy();
        stream?.destroy();
        done(failed(), null);
      }
      signal.addEventListener('abort', fail, { once: true });
      socket.once('error', fail);
      function negotiate() {
        if (settled) return;
        try {
          stream = secure({ socket, servername: target.hostname, rejectUnauthorized: true, ALPNProtocols: ['http/1.1'] });
          stream.once('error', fail);
          stream.once('secureConnect', () => {
            if (settled) return;
            if (!stream.authorized) return fail();
            cleanup();
            done(null, stream);
          });
        } catch { fail(); }
      }
      try {
        socket.connect(path, () => {
          if (!settled) socket.write(nonce, 'ascii', error => error ? fail() : negotiate());
        });
      } catch { fail(); }
    },
  });
  const destroy = () => dispatcher.destroy(failed()).catch(() => {});
  signal.addEventListener('abort', destroy, { once: true });
  // Never follow a redirect, reuse this socket or retry another request.
  const response = await fetch(request, { dispatcher, redirect: 'error', signal });
  // Graceful close completes once the outstanding response stream ends.
  // Until then revocation both aborts fetch and destroys this dispatcher.
  const release = () => {
    signal.removeEventListener('abort', destroy);
    finish();
  };
  dispatcher.close().then(release, abort);
  return response;
}
