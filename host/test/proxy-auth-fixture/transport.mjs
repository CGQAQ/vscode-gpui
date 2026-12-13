// Replace only terminal transports. The Code - OSS workspace, resolver,
// proxy-agent CONNECT interceptors and credential parser remain real.
import { createRequire } from 'node:module';
import { Duplex } from 'node:stream';
import net from 'node:net';
import tls from 'node:tls';

const require = createRequire(import.meta.resolve('@vscode/proxy-agent'));
const undici = require('undici');
const { HttpsProxyAgent } = require('https-proxy-agent');
const blocked = () => { throw new Error('Offline proxy fixture attempted network I/O'); };
net.connect = net.createConnection = net.Socket.prototype.connect = tls.connect = blocked;

const fixture = globalThis.offlineProxy = { calls: [], mode: 'basic' };
const header = 'Basic ' + Buffer.from('sample:example').toString('base64');
function response(proxy, headers) {
  if (Array.isArray(headers)) headers = Object.fromEntries(headers);
  const auth = new Headers(headers).get('Proxy-Authorization');
  fixture.calls.push({ proxy: new URL(proxy).origin, approved: auth ? auth === header : null });
  if ((fixture.mode === 'redirect' && fixture.calls.length === 1) || fixture.mode === 'ok' || (auth && fixture.mode !== 'rejected')) return { statusCode: 200, headers: {} };
  return { statusCode: 407, headers: { 'proxy-authenticate': fixture.mode === 'kerberos'
    ? 'Negotiate' : ['Negotiate', 'Basic realm="untrusted-challenge-value"'] } };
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
    const redirect = fixture.mode === 'redirect' && fixture.calls.length === 0;
    const controller = { abort() {}, pause() {}, resume() {} };
    const reply = (status, headers = {}) => {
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
const nativeFetch = globalThis.fetch;
globalThis.fetch = async (input, init) => {
  if (!init?.dispatcher?.offlineConnect) return new Response('DIRECT');
  if (fixture.mode === 'nested') {
    fixture.mode = 'basic';
    return globalThis.fetch('https://nested.invalid');
  }
  return nativeFetch(input, init);
};
