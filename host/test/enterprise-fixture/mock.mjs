// Ephemeral signing key, offline device grant and synthetic resource clients.
// Delegate only to the existing fail-closed, synthetic device-inspection server.
import '../device-fixture/mock.mjs';
import { generateKeyPairSync, sign } from 'node:crypto';
import { appendFileSync } from 'node:fs';

const original = globalThis.fetch;
const log = label => { if (process.env.DEVICE_LOG) appendFileSync(process.env.DEVICE_LOG, label + '\n'); };
const mode = process.env.DEVICE_CASE;
const resource = 'https://tools.invalid/mcp';
const issuer = mode.startsWith('root') ? 'https://login.invalid' : 'https://login.invalid/org';
const confidential = mode === 'confidential' || mode === 'echo';
const audience = 'https://id.invalid/tenant';
const { privateKey, publicKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
const jwk = { ...publicKey.export({ format: 'jwk' }), kid: 'test-key', use: 'sig', alg: 'ES256' };
const encode = object => Buffer.from(JSON.stringify(object)).toString('base64url');
const now = Math.floor(Date.now() / 1000);
function make(aud, extra) {
  const text = encode({ alg: 'ES256', kid: 'test-key' }) + '.' + encode({
    iss: issuer, sub: 'synthetic', aud, iat: now, exp: now + 300, ...extra,
  });
  const signature = sign('sha256', Buffer.from(text), { key: privateKey, dsaEncoding: 'ieee-p1363' });
  if (mode === 'forged' && aud === audience) signature[0] ^= 1;
  return text + '.' + signature.toString('base64url');
}
const identity = make(mode === 'id' ? 'other' : 'organization',
  mode === 'root-claim' ? { iss: issuer + '/' } : {});
const assertion = make(mode === 'audience' ? 'https://other.invalid' : audience, { jti: 'id', scope: mode === 'jag-scope' ? 'tools.write' : 'tools.read',
  resource: mode === 'jag-resource' ? 'https://other.invalid' : resource, client_id: mode === 'client' ? 'organization' : 'tool-client' });
const exchange = 'urn:ietf:params:oauth:grant-type:token-exchange';
const device = 'urn:ietf:params:oauth:grant-type:device_code';
const redeem = 'urn:ietf:params:oauth:grant-type:jwt-bearer';
const assertionType = 'urn:ietf:params:oauth:token-type:id-jag';
const fail = () => { log('unexpected'); throw new Error('private-fixture'); };
globalThis.fetch = async (url, init) => {
  if (mode.startsWith('invalid-profile-') || url === resource || url === 'https://tools.invalid/metadata') {
    return original(url, init);
  }
  const headers = new Headers(init.headers);
  if (init.credentials !== 'omit' || init.redirect !== 'error' || !init.signal ||
      headers.has('authorization') || headers.has('cookie')) return fail();
  if (url === 'https://id.invalid/.well-known/oauth-authorization-server/tenant') {
    log('resource discovery');
    return Response.json({ issuer: audience, grant_types_supported: [redeem],
      token_endpoint: mode === 'endpoint' ? 'https://unknown.invalid/token' : 'https://id.invalid/redeem',
      token_endpoint_auth_methods_supported: confidential ? ['client_secret_post'] : ['none', 'client_secret_post'] });
  }
  if (url === issuer + '/.well-known/openid-configuration') {
    log('login discovery');
    return Response.json({ issuer: mode === 'root-discovery' ? issuer + '/' : issuer, grant_types_supported: [device, exchange],
      authorization_endpoint: 'https://unknown.invalid/callback', token_endpoint_auth_methods_supported: ['none'],
      token_endpoint: 'https://login.invalid/token', device_authorization_endpoint: 'https://login.invalid/device',
      jwks_uri: mode === 'keys' ? 'https://unknown.invalid/keys' : 'https://login.invalid/keys' });
  }
  if (url === 'https://login.invalid/keys') return Response.json({ keys: [jwk] });
  const form = new URLSearchParams(init.body);
  if (form.has('redirect_uri')) return fail();
  if (confidential && url === 'https://id.invalid/redeem') {
    if (form.get('client_secret') !== 'private-synthetic-value') return fail();
  } else if (form.has('client_secret')) return fail();
  const client = form.get('client_id');
  const grant = form.get('grant_type');
  if (url === 'https://login.invalid/device') {
    if (client !== 'organization' || form.get('scope') !== 'openid' || form.has('resource')) return fail();
    log('sign in');
    return Response.json({ device_code: 'private-device', user_code: 'EXAMPLE', interval: 1,
      expires_in: 180, verification_uri: 'https://login.invalid/verify' });
  }
  if (url === 'https://login.invalid/token' && grant === device) {
    if (client !== 'organization' || form.has('resource') || form.get('device_code') !== 'private-device') return fail();
    return Response.json({ token_type: 'Bearer', scope: 'openid', expires_in: 180,
      id_token: identity, access_token: 'private-login', refresh_token: 'private-refresh' });
  }
  if (form.get('resource') !== resource || form.get('scope') !== 'tools.read') return fail();
  if (url === 'https://login.invalid/token' && grant === exchange) {
    if (client !== 'organization' || form.get('subject_token') !== identity ||
        form.get('requested_token_type') !== assertionType || form.get('audience') !== audience) return fail();
    log('exchange');
    return Response.json({ issued_token_type: assertionType, access_token: assertion });
  }
  if (url === 'https://id.invalid/redeem' && grant === redeem) {
    if (client !== 'tool-client' || form.get('assertion') !== assertion) return fail();
    log('redeem');
    if (mode === 'stall') return new Promise((_, reject) => init.signal.addEventListener('abort', () => {
      log('aborted'); reject(new Error('private-redeem-error'));
    }));
    return Response.json({ token_type: 'Bearer', access_token: mode === 'echo' ? form.get('client_secret') : 'test-opaque-private-token', expires_in: 300,
      scope: mode === 'scope' ? 'tools.write' : 'tools.read', resource });
  }
  return fail();
};
