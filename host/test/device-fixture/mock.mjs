// Preloaded in the disposable test host only. No fallback to network access.
import { appendFileSync } from 'node:fs';
const mode = process.env.DEVICE_CASE ?? 'normal';
const log = text => { if (process.env.DEVICE_LOG) appendFileSync(process.env.DEVICE_LOG, text + '\n'); };
const issuer = 'https://id.invalid/tenant';
const resource = 'https://tools.invalid/mcp';
const bearer = 'test-opaque-private-token';
let attempts = 0, polls = 0;

globalThis.fetch = async (url, init) => {
  const target = new URL(url);
  const path = target.pathname;
  const headers = new Headers(init.headers);
  const auth = headers.get('authorization');
  const challenge = mode === 'cross-resource' ? 'https://other.invalid/metadata' : 'https://tools.invalid/metadata';
  const fail = () => { log('unexpected'); throw new Error('mock request rejected'); };
  if (url === resource) {
    if (init.redirect !== 'manual') return fail();
    const request = init.body ? JSON.parse(new TextDecoder().decode(init.body)) : {};
    log((request.method ?? init.method) + (auth ? ' authenticated' : ''));
    const challengeNow = mode === 'late' ? request.method === 'tools/list' : !auth || mode === 'reject-token';
    if (challengeNow) return new Response(null, { status: 401, headers: {
      'WWW-Authenticate': 'Bearer resource_metadata="' + challenge + '", scope="tools.read"',
    } });
    if (mode !== 'late' && auth !== 'Bearer ' + bearer) return fail();
    if (init.method === 'GET') return new Response(null, { status: 405 });
    if (!request.id) return new Response(null, { status: 202 });
    const result = request.method === 'initialize' ? { protocolVersion: request.params.protocolVersion,
      serverInfo: { name: 'Test device server', version: '1' }, capabilities: { tools: {} } } :
      { tools: [{ name: 'device.authorized' }] };
    return Response.json({ jsonrpc: '2.0', id: request.id, result }, { headers: { 'Mcp-Session-Id': 'local' } });
  }
  if (auth || init.credentials !== 'omit' || init.redirect !== 'error' || !init.signal || headers.has('cookie')) return fail();
  log(path);
  if (url === 'https://tools.invalid/metadata') {
    if (mode === 'large') return Response.json({ metadata: 'x'.repeat(70000) });
    if (mode === 'redirect') return new Response(null, { status: 302, headers: { location: 'https://other.invalid/' } });
    return Response.json({ resource: mode === 'resource' ? resource + '/extra' : resource, authorization_servers: [issuer] });
  }
  if (url === 'https://id.invalid/.well-known/oauth-authorization-server/tenant') return Response.json({
    issuer: mode === 'issuer' ? issuer + '/' : issuer, device_authorization_endpoint: 'https://id.invalid/device',
    token_endpoint: mode === 'endpoint' ? 'https://other.invalid/token' : 'https://id.invalid/token',
    authorization_endpoint: 'https://other.invalid/callback', scopes_supported: ['offline_access'],
    registration_endpoint: 'https://id.invalid/register',
  });
  if (url === 'https://id.invalid/register') {
    const body = JSON.parse(init.body);
    if (body.redirect_uris || body.token_endpoint_auth_method !== 'none' ||
        body.grant_types.join(' ') !== 'urn:ietf:params:oauth:grant-type:device_code') return fail();
    return Response.json({ client_id: 'example' }, { status: 201 });
  }
  const form = new URLSearchParams(init.body);
  if (form.get('resource') !== resource || form.has('client_secret')) return fail();
  if (url === 'https://id.invalid/device') {
    attempts++;
    if (form.get('scope') !== 'tools.read') return fail();
    if (mode === 'invalid-client' && attempts === 1) return Response.json({ error: 'invalid_client' }, { status: 400 });
    if (form.get('client_id') !== (mode === 'invalid-client' ? 'second' : 'example')) return fail();
    return Response.json({ device_code: 'private-device', user_code: 'SAMPLE-123',
      verification_uri: mode === 'page' ? 'https://other.invalid/login' : 'https://id.invalid/login',
      interval: 1, expires_in: mode === 'short' && attempts === 1 ? 1 : 120 });
  }
  if (url !== 'https://id.invalid/token' || form.get('device_code') !== 'private-device' ||
      form.get('grant_type') !== 'urn:ietf:params:oauth:grant-type:device_code') return fail();
  polls++;
  if (mode === 'pending' && polls === 1) return Response.json({ error: 'authorization_pending' }, { status: 400 });
  if (mode === 'renew' && polls === 1) return Response.json({ error: 'expired_token' }, { status: 400 });
  if (mode === 'stall') return new Promise((_, reject) => init.signal.addEventListener('abort', () => {
    log('aborted'); reject(new Error('private-fixture'));
  }));
  if (mode === 'denied') return Response.json({ error: 'access_denied', error_description: 'private-fixture' }, { status: 400 });
  return Response.json({ access_token: bearer, token_type: 'Bearer', expires_in: 90,
    scope: mode === 'scope' ? 'tools.read tools.write' : 'tools.read', refresh_token: 'private-refresh' });
};
