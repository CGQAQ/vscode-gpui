// Local development only. Never resolve a name, probe a destination or
// contact the target until a client connects to an approved listener.
import { createServer, Socket } from 'node:net';

export function endpoint(host, port) {
  if (!Number.isInteger(port) || port < 1 || port > 65535) return;
  if (host === 'localhost' || host === '127.0.0.1') return { host: '127.0.0.1', port };
  if (host === '::1' || host === '[::1]') return { host: '::1', port };
}

export function parseEndpoint(text, allowBare = false) {
  if (typeof text !== 'string') return;
  const parts = /^(?:(localhost|127\.0\.0\.1|\[::1\]):)?([0-9]{1,5})$/.exec(text);
  if (!parts || (!parts[1] && !allowBare)) return;
  return endpoint(parts[1] ?? '127.0.0.1', Number(parts[2]));
}

export const address = ({ host, port }) => (host === '::1' ? '[::1]' : host) + ':' + port;

export function listen(remote, port, onError) {
  const sockets = new Set();
  let closed = false;
  const server = createServer({ allowHalfOpen: true }, client => {
    if (closed || client.remoteAddress !== '127.0.0.1') return client.destroy();
    const upstream = new Socket({ allowHalfOpen: true });
    const end = () => {
      sockets.delete(end);
      client.destroy();
      upstream.destroy();
    };
    sockets.add(end);
    client.on('error', end).on('close', end);
    upstream.on('error', end).on('close', end).setTimeout(10000, end);
    upstream.connect(remote.port, remote.host, () => {
      upstream.setTimeout(0);
      upstream.pipe(client);
      client.pipe(upstream);
    });
  });
  server.maxConnections = 64;
  const close = () => {
    if (closed) return;
    closed = true;
    if (server.listening) server.close();
    for (const end of sockets) end();
  };
  const ready = new Promise((resolve, reject) => {
    const fail = error => {
      if (port && error.code === 'EADDRINUSE' && !closed) bind(0);
      else reject(error);
    };
    function bind(localPort) {
      server.once('error', fail);
      server.listen({ host: '127.0.0.1', port: localPort, exclusive: true });
    }
    server.once('listening', () => {
      server.off('error', fail).on('error', onError);
      if (closed) {
        server.close();
        reject(new Error('Port forwarding cancelled.'));
      } else {
        resolve(endpoint('127.0.0.1', server.address().port));
      }
    });
    bind(port);
  });
  return { close, ready };
}
