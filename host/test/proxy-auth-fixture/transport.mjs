// Replace only terminal transports. The Code - OSS workspace, resolver,
// proxy-agent CONNECT interceptors and credential parser remain real.
import { createRequire, syncBuiltinESMExports } from 'node:module';
import { Duplex } from 'node:stream';
import net from 'node:net';
import tls from 'node:tls';

// Resolve from the launched host. A staged app has its own dependencies,
// distinct from those beside this checkout's test fixtures.
const hostRequire = createRequire(process.argv[1]);
const require = createRequire(hostRequire.resolve('@vscode/proxy-agent'));
const undici = require('undici');
const { HttpsProxyAgent } = require('https-proxy-agent');
const blocked = () => { throw new Error('Offline proxy fixture attempted network I/O'); };
net.connect = net.createConnection = blocked;
// Only an in-memory lease is valid. Exercise the actual destination connector,
// TLS policy and one-use gate without ever touching a socket or a provider.
const accepted = new WeakSet();
net.Socket.prototype.connect = function (path, ready) {
  if (path !== '/tmp/code-gpui-abcdefghijklmnopqrstuvwx/tunnel') return blocked();
  this.write = (data, encoding, complete) => {
    if (data !== 'a'.repeat(43) || encoding !== 'ascii') return complete(new Error('Invalid lease'));
    accepted.add(this);
    queueMicrotask(complete);
  };
  queueMicrotask(ready);
};
tls.connect = options => {
  if (!accepted.delete(options.socket) || options.servername !== 'service.invalid' ||
      options.rejectUnauthorized !== true || options.ALPNProtocols.join() !== 'http/1.1') return blocked();
  const stream = new Duplex({ read() {}, write(_bytes, _encoding, done) { done(); } });
  stream.authorized = fixture.mode !== 'bad-destination';
  queueMicrotask(() => stream.emit('secureConnect'));
  return stream;
};
syncBuiltinESMExports();

const fixture = globalThis.offlineProxy = { calls: [], mode: 'basic' };
const header = 'Basic ' + Buffer.from('sample:example').toString('base64');
function response(proxy, headers) {
  if (Array.isArray(headers)) headers = Object.fromEntries(headers);
  const auth = new Headers(headers).get('Proxy-Authorization');
  fixture.calls.push({ proxy: new URL(proxy).origin, approved: auth ? auth === header : null });
  if ((fixture.mode === 'redirect' && fixture.calls.length === 1) || fixture.mode === 'ok' || (auth && fixture.mode !== 'rejected')) return { statusCode: 200, headers: {} };
  return { statusCode: 407, headers: { 'proxy-authenticate': fixture.mode === 'kerberos'
    ? 'Negotiate' : fixture.mode === 'ntlm' ? ['NTLM', 'Basic'] : ['Negotiate', 'Basic realm="untrusted-challenge-value"'] } };
}
HttpsProxyAgent.prototype.connect = async function (request) {
  const headers = typeof this.proxyHeaders === 'function' ? this.proxyHeaders() : this.proxyHeaders;
  const reply = response(this.proxy, headers);
  if (fixture.mode === 'switched') this.proxy = new URL('https://other.invalid');
  request.emit('proxyConnect', reply);
  return new Duplex({ read() {}, write(_chunk, _encoding, next) { next(); } });
};
undici.Pool = class {
  constructor(origin) { this.origin = origin; }
  compose(interceptor) {
    return interceptor((options, handler) => {
      const { statusCode, headers } = response(this.origin, options.headers);
      const controller = { abort: error => handler.onResponseError(controller, error) };
      handler.onRequestUpgrade(controller, statusCode, headers);
    });
  }
};
// Exercise native fetch's dispatcher and redirect loop. No sockets exist:
// the CONNECT interceptor gets a synthetic proxy reply, and the dispatcher
// feeds the corresponding HTTP status (including a real 302) back to fetch.
undici.ProxyAgent = class extends undici.Dispatcher {
  constructor(opts) {
    super();
    this.offlineConnect = opts.clientFactory(opts.uri, {});
  }
  dispatch(options, handler) {
    if (fixture.mode === 'iterable') {
      const headers = Array.isArray(options.headers) ? options.headers : Object.entries(options.headers).flat();
      fixture.kept = headers.includes('not-for-retry');
    }
    const redirect = fixture.mode === 'redirect' && fixture.calls.length === 0;
    const controller = { abort() {}, pause() {}, resume() {} };
    const reply = (status, headers = {}) => {
      // Fetch reads these instead of the parsed headers since Node 26.
      controller.rawHeaders = Object.entries(headers).flat().map(value => Buffer.from(value));
      handler.onRequestStart(controller);
      handler.onResponseStart(controller, status, headers, 'Synthetic');
      handler.onResponseEnd(controller, {});
    };
    this.offlineConnect({ headers: {}, path: new URL(options.origin).host }, {
      onRequestStart() {},
      onRequestUpgrade: () => redirect ? reply(302, { location: 'https://redirect.invalid/other' }) : reply(200),
      onResponseError: () => reply(403),
    });
    return true;
  }
};
// No socket, platform provider or credentials. Record the narrow, anonymous
// request handed to a fresh tunnel-only dispatcher.
undici.Client = class {
  constructor(origin, options) {
    this.offlineTunnel = origin;
    this.connect = url => new Promise(resolve => options.connect(new URL(url), (error, stream) => {
      stream?.destroy();
      resolve(!error && !!stream);
    }));
  }
  async close() { await this.pending; }
  async destroy() {
    fixture.destroyed = true;
    this.release?.();
  }
};
const nativeFetch = globalThis.fetch;
globalThis.fetch = async (input, init) => {
  if (init?.dispatcher?.offlineTunnel) {
    const client = init.dispatcher;
    if (await client.connect('https://other.invalid') || !await client.connect(client.offlineTunnel) ||
        await client.connect(client.offlineTunnel)) throw new Error('Destination denied');
    fixture.calls.push({ tunnel: init.dispatcher.offlineTunnel, redirect: init.redirect,
      method: input.method, proxyHeader: input.headers.has('Proxy-Authorization') });
    if (fixture.mode === 'stream') {
      fixture.destroyed = false;
      client.pending = new Promise(resolve => { client.release = resolve; });
      return new Response(new ReadableStream({
        start(controller) {
          init.signal.addEventListener('abort', () => controller.error(new Error('Canceled')), { once: true });
        },
      }));
    }
    return new Response('Approved');
  }
  if (!init?.dispatcher?.offlineConnect) return new Response('DIRECT');
  if (fixture.mode === 'nested') {
    fixture.mode = 'basic';
    return globalThis.fetch('https://nested.invalid');
  }
  return nativeFetch(input, init);
};
