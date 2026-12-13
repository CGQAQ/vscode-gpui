// OAuth device authorization for a single reviewed MCP inspection. Never
// reuse the launch headers or the browser redirect and callback flows.
import { setTimeout as delay } from 'node:timers/promises';
import { parseWWWAuthenticateHeader } from 'vs/base/common/oauth.js';
import { URI } from 'vs/base/common/uri.js';
import { check, printable } from './review.mjs';
import { withoutProxyAuthorization } from '../proxy-auth.mjs';

const grant = 'urn:ietf:params:oauth:grant-type:device_code';
const maxJson = 64 * 1024;

export function endpoint(raw, origin) {
  check(printable(raw, 512) && /^https:\/\/[^\s\\?#]+$/.test(raw));
  const url = new URL(raw);
  check(!url.username && !url.password && !url.host.includes('@') &&
    (!origin || url.origin === origin) && (url.href === raw || url.origin === raw));
  return url;
}

// Only these calls may talk to the authorization server. Check the lease
// immediately before each request and after consuming the bounded response.
export async function exchange(flow, url, body, allowErrors = false) {
  await flow.verify();
  const signal = AbortSignal.any([flow.abort.signal, AbortSignal.timeout(15000)]);
  const headers = { Accept: 'application/json' };
  if (body) headers['Content-Type'] = body instanceof URLSearchParams
    ? 'application/x-www-form-urlencoded' : 'application/json';
  const response = await withoutProxyAuthorization(() => fetch(url, {
    signal, redirect: 'error', credentials: 'omit', cache: 'no-store',
    method: body ? 'POST' : 'GET', headers, body: body?.toString(),
  }));
  const reader = response.body?.getReader();
  check(reader);
  try {
    const status = response.status;
    check(status === 200 || (status === 201 && typeof body === 'string') ||
      (allowErrors && [400, 401].includes(status)));
    check(/^application\/json(?:\s*;|$)/i.test(response.headers.get('content-type') ?? ''));
    check(Number(response.headers.get('content-length')) <= maxJson);
    const chunks = [];
    let size = 0;
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      size += value.byteLength;
      check(size <= maxJson);
      chunks.push(value);
    }
    const data = JSON.parse(Buffer.concat(chunks).toString('utf8'));
    check(data && typeof data === 'object' && !Array.isArray(data));
    check(status < 300 ? !Object.hasOwn(data, 'error') : typeof data.error === 'string');
    await flow.verify();
    return data;
  } finally { reader.cancel().catch(() => {}); }
}

export function scopesOf(value) {
  check(printable(value, 512));
  const scopes = value.split(' ').filter(Boolean);
  check(scopes.length <= 12 && scopes.every(scope => /^[\x21\x23-\x5b\x5d-\x7e]{1,96}$/.test(scope)
    && scope !== 'offline_access'));
  return [...new Set(scopes)].sort();
}

export async function metadata(flow, headers) {
  const raw = headers.get('WWW-Authenticate');
  check(printable(raw, 2048));
  const challenges = parseWWWAuthenticateHeader(raw).filter(c => c.scheme.toLowerCase() === 'bearer');
  check(challenges.length === 1);
  const { resource_metadata, scope } = challenges[0].params;
  const resource = endpoint(flow.url);
  const path = resource.pathname === '/' ? '' : resource.pathname;
  const location = endpoint(resource_metadata ?? resource.origin + '/.well-known/oauth-protected-resource' + path, resource.origin);
  await flow.confirm('Review device sign-in?', flow.owner + '\nServer ' + flow.url +
    '\nRead public sign-in settings from ' + location.href +
    '\nNo account information will be sent during discovery.', 'Review');
  const info = await exchange(flow, location.href);
  check(info.resource === flow.url && !info.signed_metadata && Array.isArray(info.authorization_servers) &&
    info.authorization_servers.length >= 1);
  const issuer = info.authorization_servers[0];
  const authority = endpoint(issuer);
  const scopes = scopesOf(scope ?? '');
  const enterprise = await flow.enterpriseOption(info, scopes);
  if (enterprise) return enterprise;
  const issuerPath = authority.pathname === '/' ? '' : authority.pathname;
  const discovery = authority.origin + '/.well-known/oauth-authorization-server' + issuerPath;
  await flow.confirm('Check this sign-in provider?', 'Server ' + flow.url + '\nIssuer ' + issuer +
    '\nRead public configuration from ' + discovery +
    '\nScopes ' + (scopes.join(', ') || '(provider defaults)'), 'Check Provider');
  const data = await exchange(flow, discovery);
  check(data.issuer === issuer && !data.signed_metadata &&
    (!data.grant_types_supported || (Array.isArray(data.grant_types_supported) && data.grant_types_supported.includes(grant))));
  const token_endpoint = endpoint(data.token_endpoint, authority.origin).href;
  const device_authorization_endpoint = endpoint(data.device_authorization_endpoint, authority.origin).href;
  if (data.registration_endpoint) flow.registration = endpoint(data.registration_endpoint, authority.origin).href;
  flow.details = 'Provider ' + issuer + '\nServer ' + flow.url +
    '\nScopes ' + (scopes.join(', ') || '(provider defaults)') +
    '\nDevice request ' + device_authorization_endpoint + '\nToken request ' + token_endpoint;
  // Explicitly construct both objects. Forwarding arbitrary metadata enables
  // callback flows, implicit offline access or unreviewed registration URLs.
  return {
    authorizationServer: URI.parse(issuer),
    resourceMetadata: { resource: flow.url },
    serverMetadata: { issuer, token_endpoint, device_authorization_endpoint },
    scopes,
  };
}

export function clientId(value) {
  check(typeof value === 'string' && /^[\x21-\x7e]{1,256}$/.test(value));
  return value;
}

export async function registerClient(flow) {
  const result = await exchange(flow, flow.registration, JSON.stringify({
    client_name: 'Code GPUI', token_endpoint_auth_method: 'none', grant_types: [grant], response_types: [],
  }));
  check(!result.client_secret && (!result.token_endpoint_auth_method || result.token_endpoint_auth_method === 'none'));
  return clientId(result.client_id);
}

// Keep the approved resource and scopes identical across requests. A device
// code and any refresh token returned by the server never enter the UI or logs.
async function attempt(flow, provider) {
  // The IdP issues only the login identity. Resource and audience belong
  // to the later ID-JAG exchange, never the OpenID device grant.
  const { serverMetadata: server, scopes } = flow.enterprise?.login ?? flow.metadata;
  const base = { client_id: flow.clientId, ...(flow.enterprise ? {} : { resource: flow.url }) };
  const scope = scopes.join(' ');
  const code = await exchange(flow, server.device_authorization_endpoint,
    new URLSearchParams(scope ? { ...base, scope } : base), true);
  if (code.error === 'invalid_client') return code.error;
  check(!code.error && printable(code.device_code, 2048) && code.device_code &&
    printable(code.user_code, 64) && code.user_code.trim() &&
    Number.isSafeInteger(code.expires_in) && code.expires_in > 0);
  const origin = endpoint(server.issuer).origin;
  const page = endpoint(code.verification_uri, origin).href;
  const expires = Date.now() + Math.min(900, code.expires_in) * 1000;
  let interval = code.interval ?? 5;
  check(Number.isSafeInteger(interval) && interval > 0 && interval <= 900);
  flow.code = { user: code.user_code, page, expires };
  try {
    const answered = await provider._proxy.$showDeviceCodeModal(code.user_code, page);
    await flow.verify();
    if (Date.now() >= expires) return 'expired_token';
    check(answered);
  } finally { flow.code = undefined; }

  while (Date.now() < expires) {
    await delay(Math.min(expires - Date.now(), interval * 1000), undefined, { signal: flow.abort.signal });
    if (Date.now() >= expires) break;
    const data = await exchange(flow, server.token_endpoint, new URLSearchParams({
      ...base, grant_type: grant, device_code: code.device_code,
    }), true);
    if (data.error === 'authorization_pending') continue;
    if (data.error === 'slow_down') { interval += 5; continue; }
    if (data.error === 'expired_token' || data.error === 'invalid_client') return data.error;
    if (Date.now() >= expires && !data.error) return 'expired_token';
    check(!data.error && typeof data.token_type === 'string' &&
      data.token_type.toLowerCase() === 'bearer' && typeof data.access_token === 'string' &&
      /^[a-zA-Z0-9._~+/-]{1,16384}=*$/.test(data.access_token));
    check(data.scope === undefined || scopesOf(data.scope).join(' ') === scope);
    const seconds = data.expires_in ?? 900;
    check(Number.isSafeInteger(seconds) && seconds > 0);
    flow.expires = Date.now() + Math.min(900, seconds) * 1000;
    const session = { access_token: data.access_token, token_type: 'Bearer', scope, expires_in: seconds };
    if (flow.enterprise) session.id_token = flow.enterprise.identity(data);
    return session;
  }
  return 'expired_token';
}

export async function authorize(flow, provider, token) {
  const listener = token.onCancellationRequested(() => flow.cancel());
  try {
    check(!token.isCancellationRequested);
    const first = await attempt(flow, provider);
    if (typeof first !== 'string') return first;
    const change = first === 'invalid_client';
    check(!change || !flow.enterprise); // Never replace the configured enterprise client.
    flow.retry = change ? 'The provider rejected this client ID. Enter another public client ID?' :
      'The device code expired. Request a new code?';
    check(await provider._proxy.$showContinueNotification(flow.retry));
    flow.retry = undefined;
    if (change) {
      flow.replacing = true;
      await provider._generateNewClientId();
      check(!flow.replacing && flow.clientId === provider.clientId);
    }
    const second = await attempt(flow, provider);
    check(typeof second !== 'string');
    return second;
  } finally { listener.dispose(); }
}
