// The pinned CONNECT transports call lookup first without a challenge and
// again on 407, sharing a state object only for the lifetime of that CONNECT.
// A cached lookup can send Basic credentials without a new challenge. Keep
// the pinned parser/encoder, but create it for one challenged retry only.
import { retryRequest, retryThroughTunnel } from './proxy-tunnel.mjs';
import { AsyncLocalStorage } from 'node:async_hooks';
import { randomUUID } from 'node:crypto';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { localProgressId } from './ui-native.mjs';

const requests = new AsyncLocalStorage();
const disabled = new AsyncLocalStorage();

// Sensitive operations (including MCP flows) must not solicit credentials,
// even through nested calls to a different patched network API.
export function withoutProxyAuthorization(operation) {
  return disabled.run(true, operation);
}
const cancel = { handle: 0, title: 'Cancel', isCloseAffordance: true };
const validText = (s, max) => typeof s === 'string' && s.length > 0 && s.length <= max && s.isWellFormed() && !/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u.test(s);
let revision = 0, challenge, selectedProxy = () => undefined;

function endpoint(raw) {
  if (!validText(raw, 384) || /[\\@\s?#]/.test(raw)) return;
  const url = URL.parse(raw);
  if (!url?.hostname || url.pathname !== '/' || url.username || url.password || url.port === '0') return;
  if (url.protocol !== 'https:' && !(url.protocol === 'http:' && ['127.0.0.1', '[::1]'].includes(url.hostname))) return;
  return url.origin;
}

function scope(signal, url) {
  const target = URL.parse(url);
  if (!target?.hostname || !['https:', 'http:'].includes(target.protocol) || target.origin.length > 320) return;
  const source = new AbortController();
  const abort = () => source.abort();
  signal?.addEventListener('abort', abort, { once: true });
  if (signal?.aborted) abort();
  return {
    origin: target.origin, revision, signal: source.signal,
    finish() {
      signal?.removeEventListener('abort', abort);
      abort();
    },
  };
}

// Ignore custom dispatchers/agents and requests with custom TLS options.
// We cannot attest the proxy endpoint or lifetime of those connections.
export async function scopedFetch(fetch, url, input, init, signal, originalFetch) {
  if (disabled.getStore() || init?.dispatcher) return withoutProxyAuthorization(() => fetch(input, init));
  const context = scope(signal, url);
  if (context) {
    context.fetch = true;
    if (selectedProxy()) context.retry = retryRequest(input, init, context.origin);
  }
  try {
    let result;
    try { result = await requests.run(context, () => fetch(input, init)); }
    catch (error) { if (!context?.tunnel) throw error; }
    if (!context?.tunnel) return result;
    result?.body?.cancel().catch(() => {});
    if (!live(context) || context.retry.signal.aborted) throw new Error('Proxy approval expired.');
    const lease = context.tunnel;
    context.tunnel = undefined;
    return await withoutProxyAuthorization(() => retryThroughTunnel(originalFetch, context.retry, lease));
  } finally {
    context?.tunnel?.abort();
    context?.finish?.();
  }
}

// The pinned resolver chooses its cached agent once, but native fetch can
// dispatch subsequent redirects through that same agent. Verify the actual
// transport origin on every dispatch. Never relabel or authorize a redirect.
export function bindProxyDispatch(dispatch) {
  return (options, handler) => {
    const flow = requests.getStore();
    if (!flow?.fetch || disabled.getStore()) return withoutProxyAuthorization(() => dispatch(options, handler));
    if (URL.parse(options.origin)?.origin !== flow.origin) flow.finish();
    else flow.dispatched = true;
    return dispatch(options, handler);
  };
}

export function scopedHttps(patch) {
  function wrap(original) {
    return function (...args) {
      const supplied = typeof args[0] === 'string' || args[0] instanceof URL;
      const opts = args[supplied ? 1 : 0] ?? {};
      const url = supplied ? URL.parse(args[0]) : undefined;
      // createHttpPatch merges options into { hostname: url.hostname, ... }.
      // An option named host is a fallback, not an override of hostname.
      const hostname = Object.hasOwn(opts, 'hostname') ? opts.hostname : url?.hostname;
      const host = hostname || opts.host;
      const port = (Object.hasOwn(opts, 'port') ? opts.port : url?.port) || opts.defaultPort;
      const safe = !opts.agent && !opts.socketPath && !opts.ca && !opts.lookup && !opts.checkServerIdentity &&
        !opts.testCertificates && !opts._vscodeTestReplaceCaCerts && opts.rejectUnauthorized !== false;
      if (disabled.getStore() || !safe || !host || /[\/\\?#@\s]/.test(host)) {
        return withoutProxyAuthorization(() => original.apply(this, args));
      }
      const authority = host.includes(':') && !host.startsWith('[') ? '[' + host + ']' : host;
      const context = scope(opts.signal, 'https://' + authority + (port ? ':' + port : ''));
      try {
        const result = requests.run(context, () => original.apply(this, args));
        if (context) {
          context.request = result;
          result.once('close', context.finish);
        }
        return result;
      } catch (error) { context?.finish?.(); throw error; }
    };
  }
  return { get: wrap(patch.get), request: wrap(patch.request) };
}

function live(flow) {
  return !!flow && flow.revision === revision && !flow.signal.aborted && !flow.request?.destroyed;
}

export function oneShotProxy(createLookup, workspace, log) {
  const states = new WeakMap();
  return async (proxy, header, state) => {
    const flow = requests.getStore();
    const origin = endpoint(proxy);
    if (disabled.getStore() || !origin || !live(flow) || (flow.fetch && !flow.dispatched)) return;
    if (header === undefined) {
      states.set(state, { flow, origin });
      return;
    }
    const ticket = states.get(state);
    states.delete(state);
    if (ticket?.flow !== flow || ticket.origin !== origin || challenge || flow.used) return;
    const configured = selectedProxy();
    if (configured && endpoint(configured) === origin) {
      // A configured Negotiate proxy never silently falls back to Basic or
      // NTLM, even if the server also advertises those schemes.
      const headers = Array.isArray(header) ? header : [header];
      if (!flow.retry || !headers.some(value => typeof value === 'string' && /^Negotiate$/i.test(value))) return;
      flow.used = true;
      const current = challenge = { flow, origin, configured, nonce: randomUUID() };
      try {
        const lookup = createLookup({ log, lookupKerberosAuthorization: proxyURL => {
          if (challenge !== current || !live(flow) || endpoint(proxyURL) !== origin) return;
          // The pinned URL-only RPC needs proof of this exact request. This
          // private fragment never reaches a fetch or the native proxy.
          return workspace.lookupKerberosAuthorization(origin + '/#' + current.nonce);
        } });
        const handle = await lookup(proxy, header, state);
        if (challenge === current && live(flow) && handle && handle === current.handle) {
          flow.tunnel = current.tunnel;
          current.tunnel = undefined;
        }
      } finally {
        current.tunnel?.abort();
        if (challenge === current) challenge = undefined;
      }
      // Never put the opaque local handle in Proxy-Authorization. Let the
      // challenged dispatcher stop, then retry through the approved tunnel.
      return;
    }
    const lookup = createLookup({
      log,
      async lookupAuthorization(info) {
        if (challenge || flow.used || !live(flow)) return;
        flow.used = true;
        // A one-use binding supplies the missing scheme and request lifetime
        // without accepting an arbitrary host/port as proof of a real 407.
        const current = challenge = { flow, origin, nonce: randomUUID() };
        try {
          const credentials = await workspace.lookupAuthorization({ ...info, nonce: current.nonce });
          if (challenge === current && live(flow)) return credentials;
        } finally { if (challenge === current) challenge = undefined; }
      },
    });
    const value = await lookup(proxy, header, state);
    return live(flow) ? value : undefined;
  };
}

export function createProxyAuth({ configuration, network, ui, request, cancelProxy, trusted }) {
  const progress = ui.services.MainThreadProgress;
  const env = process.env;
  const environmentProxy = env.https_proxy || env.HTTPS_PROXY || env.http_proxy || env.HTTP_PROXY;
  const setting = key => configuration.policy.getValue(key) ?? configuration.userLocal.getValue(key);
  // A separate, exact user setting is required even if PAC, workspace
  // settings, or the environment point to a working enterprise proxy.
  selectedProxy = () => {
    const user = key => configuration.userLocal.getValue(key);
    const proxy = user('http.proxy');
    const approved = user('http.proxyKerberosAllowedProxies');
    if (typeof proxy === 'string' && /^https:\/\/[a-z0-9.-]+:[1-9][0-9]{0,4}$/.test(proxy) &&
        endpoint(proxy) && Array.isArray(approved) && approved.includes(proxy) && setting('http.proxy') === proxy) return proxy;
  };
  let pending;
  // A successful native reply transfers cancellation from request() to a
  // separate lease. It outlives the prompt, the 407 callback and the arrival
  // of fetch headers. Undici drains or aborts the body before releasing it.
  const leases = new Set();
  function beginLease(requestId, signal) {
    const controller = new AbortController();
    function finish() {
      if (!leases.delete(abort)) return false;
      signal.removeEventListener('abort', abort);
      clearTimeout(timer);
      return true;
    }
    function abort() {
      if (!finish()) return;
      controller.abort();
      cancelProxy(requestId);
    }
    const timer = setTimeout(abort, 75000).unref();
    leases.add(abort);
    signal.addEventListener('abort', abort, { once: true });
    if (signal.aborted) abort();
    return { abort, finish, signal: controller.signal };
  }
  function revoke() {
    revision++;
    pending?.source.cancel();
    for (const abort of leases) abort();
  }
  async function lookup(info, kerberos = false) {
    const current = challenge;
    if (!current || pending || current.claimed || !!current.configured !== kerberos) return;
    if (kerberos ? info !== current.origin + '/#' + current.nonce : info?.nonce !== current.nonce) return;
    current.claimed = true;
    const { origin, flow } = current;
    const url = new URL(origin);
    if (!live(flow) || (!kerberos && (info.scheme !== 'basic' || info.isProxy !== true || info.host !== url.hostname ||
        info.port !== Number(url.port) || info.attempt !== 1))) return;
    const port = url.port || (url.protocol === 'https:' ? '443' : '80');
    const expected = (url.protocol === 'https:' ? 'HTTPS ' : 'PROXY ') + url.hostname + ':' + port;
    const source = new CancellationTokenSource();
    const token = source.token;
    const abort = () => source.cancel();
    pending = { source };
    const alive = () => current === challenge && live(flow) && !token.isCancellationRequested;
    async function allowed() {
      if (kerberos && (current.configured !== selectedProxy() || !flow.retry || flow.retry.signal.aborted ||
          setting('http.proxyKerberosServicePrincipal'))) return false;
      if (!alive() || endpoint(setting('http.proxy') || environmentProxy) !== origin ||
          !['on', 'override', 'fallback'].includes(setting('http.proxySupport') ?? 'override') ||
          setting('http.proxyAuthorization') || setting('http.proxyStrictSSL') === false ||
          env.NODE_TLS_REJECT_UNAUTHORIZED === '0') return false;
      return (await network.$resolveProxy(flow.origin)) === expected && await trusted() && alive();
    }
    const ask = (text, action, detail) => ui.modalMessage('warn', text, detail,
      [cancel, { handle: 1, title: action }], token);
    async function input(field) {
      const result = await request({
        type: 'pick', title: 'Proxy ' + field + ' · ' + origin, placeholder: 'Enter proxy ' + field,
        options: { password: true, prompt: 'Proxy ' + origin + ' · Only for this connection' },
      }, token);
      if (result.ok && alive()) return result.value;
    }
    const timer = setTimeout(abort, 90000);
    flow.signal.addEventListener('abort', abort, { once: true });
    try {
      if (!await allowed()) return;
      if (kerberos) {
        pending.progress = localProgressId();
        progress.$startProgress(pending.progress, { title: 'Reviewing Kerberos proxy', cancellable: true });
        const result = await request({ type: 'proxyNegotiate', proxy: current.configured, target: flow.origin }, token);
        if (!result.ok) return;
        const lease = beginLease(result.requestId, flow.retry.signal);
        current.tunnel = lease;
        const { path, nonce } = result.value ?? {};
        if (typeof path !== 'string' || !/^\/tmp\/code-gpui-[a-zA-Z0-9]{24}\/tunnel$/.test(path) ||
            typeof nonce !== 'string' || !/^[a-zA-Z0-9_-]{43}$/.test(nonce) || !await allowed()) return;
        current.tunnel = { ...lease, path, nonce };
        current.handle = randomUUID();
        return current.handle;
      }
      const detail = ['Proxy ' + origin, 'Connection to ' + flow.origin,
        'Basic authentication sends your username and password to this proxy.',
        url.protocol === 'https:' ? 'The proxy connection uses TLS.' : 'Local loopback HTTP is not encrypted.',
        'Use proxy credentials only. They will not be saved.'].join('\n');
      if (await ask('Sign in to this proxy?', 'Enter Credentials', detail) !== 1 || !await allowed()) return;
      pending.progress = localProgressId();
      progress.$startProgress(pending.progress, { title: 'Proxy authentication', cancellable: true });
      const username = await input('username');
      if (!validText(username, 256) || username.includes(':') || !username.trim() || !await allowed()) return;
      const password = await input('password');
      if (!validText(password, 2048) || !await allowed()) return;
      if (await ask('Send these proxy credentials once?', 'Send Once', detail) !== 1 || !await allowed()) return;
      return { username, password };
    } catch { /* Never propagate a user value or transport error. */ }
    finally {
      flow.signal.removeEventListener('abort', abort);
      clearTimeout(timer);
      if (pending.progress !== undefined) progress.$progressEnd(pending.progress);
      pending = undefined;
      source.dispose(true);
    }
  }
  return {
    service: {
      $lookupAuthorization: info => lookup(info),
      $lookupKerberosAuthorization: url => lookup(url, true),
    },
    revoke,
    cancelProgress(id) {
      if (!Number.isSafeInteger(id) || pending?.progress !== id) return false;
      revoke();
      return true;
    },
  };
}
