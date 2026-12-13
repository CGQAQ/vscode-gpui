// One enterprise identity, one resource, one approved MCP inspection.
// Ignore workspace configuration and review the user-level issuer explicitly.
import { createPublicKey, verify } from 'node:crypto';
import { URI } from 'vs/base/common/uri.js';
import {
  buildIdJagExchangeBody, buildResourceRedemptionBody, GRANT_TYPE_TOKEN_EXCHANGE,
  GRANT_TYPE_JWT_BEARER, TOKEN_TYPE_ID_JAG,
} from 'vs/base/common/oauth.js';
import { check, printable } from './review.mjs';
import { clientId, endpoint, exchange, scopesOf } from './authorization.mjs';

const section = 'mcp.enterpriseManagedAuth.idp';
const deviceGrant = 'urn:ietf:params:oauth:grant-type:device_code';
const supports = (list, type) => Array.isArray(list) && list.includes(type);
const singleton = (value, expected) => value === expected || (Array.isArray(value) && value.length === 1 && value[0] === expected);
const publicClient = { handle: 1, title: 'Use Public Client' };
const secretClient = { handle: 2, title: 'Enter One-Time Secret' };

function configured(configuration) {
  const value = configuration.policy.getValue(section) ?? configuration.userLocal.getValue(section);
  if (!value?.issuer || !value.clientId || value.clientSecret) return;
  // A malformed optional profile must not block ordinary device login. Once
  // selected, losing this exact profile revokes the enterprise inspection.
  try {
    endpoint(value.issuer);
    return { issuer: value.issuer, client: clientId(value.clientId) };
  } catch { return; }
}

// Only issuer-advertised signing keys at the approved origin are eligible.
// Never follow key URLs embedded in an assertion or trust decoded claims
// (especially client_id) before validating the signature.
function claims(token, keys, issuer, audience) {
  check(typeof token === 'string' && token.length <= 16384 && /^[\w-]+\.[\w-]+\.[\w-]+$/.test(token));
  const [head, payload, signature] = token.split('.');
  const header = JSON.parse(Buffer.from(head, 'base64url').toString());
  check(['RS256', 'ES256'].includes(header.alg) && printable(header.kid, 128) && header.kid &&
    !header.crit && !header.jku && !header.jwk && !header.x5u && header.b64 === undefined);
  const found = keys.filter(k => k?.kid === header.kid);
  const key = found[0];
  check(found.length === 1 && (!key.use || key.use === 'sig') && (!key.alg || key.alg === header.alg) &&
    (!key.key_ops || supports(key.key_ops, 'verify')) && !key.d);
  const publicKey = createPublicKey({ key, format: 'jwk' });
  check(header.alg === 'RS256'
    ? key.kty === 'RSA' && publicKey.asymmetricKeyDetails.modulusLength >= 2048
    : key.kty === 'EC' && key.crv === 'P-256');
  check(verify('sha256', Buffer.from(head + '.' + payload), { key: publicKey, dsaEncoding: 'ieee-p1363' },
    Buffer.from(signature, 'base64url')));
  const data = JSON.parse(Buffer.from(payload, 'base64url').toString());
  const now = Date.now() / 1000;
  check(data.iss === issuer && singleton(data.aud, audience) &&
    Number.isSafeInteger(data.exp) && data.exp > now &&
    Number.isSafeInteger(data.iat) && data.iat <= now + 30 && data.iat < data.exp &&
    (data.nbf === undefined || (Number.isSafeInteger(data.nbf) && data.nbf <= now)));
  return data;
}

export async function chooseEnterprise(flow, configuration, resource, scopes, request) {
  const config = configured(configuration);
  if (!config) return;
  const { issuer, client } = config;
  const audience = resource.authorization_servers[0];
  const scope = scopes.join(' ');
  const target = endpoint(audience), idp = endpoint(issuer);
  const details = [flow.owner, 'Server ' + flow.url, 'Resource authorization server ' + audience,
    'Resource scopes ' + (scope || '(unspecified)'), 'Enterprise issuer ' + issuer, 'Public client ' + client].join('\n');
  const choice = await flow.prompt('Choose device sign-in', details, [
    { handle: 1, title: 'Standard Device Sign-In' }, { handle: 2, title: 'Enterprise Device Sign-In' },
  ]);
  if (choice === 1) return;
  check(choice === 2 && scope && issuer !== audience && resource.authorization_servers.length === 1);
  flow.job.enterpriseCurrent = () => {
    const current = configured(configuration);
    return current?.issuer === issuer && current.client === client;
  };
  const resourceConfig = target.origin + '/.well-known/oauth-authorization-server' +
    (target.pathname === '/' ? '' : target.pathname);
  const idpConfig = issuer.replace(/\/$/, '') + '/.well-known/openid-configuration';
  await flow.confirm('Check enterprise sign-in settings?', details + '\nRead public configuration from\n' +
    resourceConfig + '\n' + idpConfig, 'Check Providers');
  const server = await exchange(flow, resourceConfig);
  check(server.issuer === audience && !server.signed_metadata &&
    (!server.grant_types_supported || supports(server.grant_types_supported, GRANT_TYPE_JWT_BEARER)));
  const redemption = endpoint(server.token_endpoint, target.origin).href;
  const methods = server.token_endpoint_auth_methods_supported;
  const buttons = [];
  if (supports(methods, 'none')) buttons.push(publicClient);
  if (supports(methods, 'client_secret_post')) buttons.push(secretClient);
  check(buttons.length);
  const login = await exchange(flow, idpConfig);
  check(login.issuer === issuer && !login.signed_metadata &&
    supports(login.grant_types_supported, deviceGrant) && supports(login.grant_types_supported, GRANT_TYPE_TOKEN_EXCHANGE) &&
    supports(login.token_endpoint_auth_methods_supported, 'none'));
  const keysUrl = endpoint(login.jwks_uri, idp.origin).href;
  const device = endpoint(login.device_authorization_endpoint, idp.origin).href;
  const tokenUrl = endpoint(login.token_endpoint, idp.origin).href;
  check(new Set([keysUrl, device, tokenUrl, redemption]).size === 4);
  flow.details = details + '\nDevice request ' + device + '\nIssuer token request ' + tokenUrl +
    '\nIssuer keys ' + keysUrl + '\nResource token request ' + redemption;
  await flow.confirm('Start enterprise device sign-in?', flow.details +
    '\nRequest only the openid login scope. No callback or refresh token will be used.', 'Sign In');
  const { keys } = await exchange(flow, keysUrl);
  check(Array.isArray(keys) && keys.length > 0 && keys.length <= 32);

  let identity, loginAccess, loginStored = false, assertion, deadline, resourceClient, approval;
  function checkGrant(resourceUrl, requestedScopes) {
    check(flow.url === resourceUrl && requestedScopes.join(' ') === scope && Date.now() < flow.expires);
  }
  flow.pendingId = client;
  flow.enterprise = {
    login: { issuer, scopes: ['openid'], serverMetadata: {
      issuer, device_authorization_endpoint: device, token_endpoint: tokenUrl,
    } },
    identity(data) {
      const id = claims(data.id_token, keys, issuer, client);
      check(!identity && printable(id.sub, 256) && id.sub && (!id.azp || id.azp === client));
      flow.expires = Math.min(flow.expires, id.exp * 1000);
      loginAccess = data.access_token;
      identity = data.id_token;
      return identity;
    },
    stored(token) {
      if (loginStored || token.scope !== 'openid' || !identity || token.id_token !== identity ||
          token.access_token !== loginAccess || token.refresh_token || Date.now() >= flow.expires) return flow.cancel();
      loginStored = true;
    },
    async exchangeIdentity(idToken, audienceUrl, resourceUrl, requestedScopes) {
      check(identity && idToken === identity && audienceUrl === audience && !assertion);
      checkGrant(resourceUrl, requestedScopes);
      await flow.confirm('Request access for this resource?', flow.details +
        '\nSend the identity token only to its issuer to obtain a signed assertion for the resource server.', 'Request Assertion');
      checkGrant(resourceUrl, requestedScopes);
      check(loginStored);
      const result = await exchange(flow, tokenUrl, buildIdJagExchangeBody(client, undefined, idToken, audience, flow.url, scopes));
      check(result.issued_token_type === TOKEN_TYPE_ID_JAG && (result.scope === undefined || scopesOf(result.scope).join(' ') === scope));
      const jag = claims(result.access_token, keys, issuer, audience);
      check(singleton(jag.resource, flow.url) && scopesOf(jag.scope).join(' ') === scope &&
        printable(jag.jti, 256) && jag.jti && printable(jag.sub, 256) && jag.sub);
      resourceClient = clientId(jag.client_id);
      check(resourceClient !== client && !resourceClient.includes('|'));
      assertion = result.access_token;
      deadline = jag.exp * 1000;
      return assertion;
    },
    tokenEndpoint(audienceUrl) {
      check(audienceUrl === audience && assertion);
      return redemption;
    },
    async prompt(id, resourceUrl) {
      check(id === resourceClient && assertion && !approval && resourceUrl === flow.url && Date.now() < deadline);
      const text = flow.details + '\nResource client ' + id +
        '\nSend the signed assertion to the resource token endpoint for this inspection only.';
      const answer = await flow.prompt('Approve this resource client?', text, buttons);
      check(Date.now() < deadline);
      if (answer === 1 && buttons.includes(publicClient)) {
        approval = 'public';
        return '';
      }
      if (answer !== 2 || !buttons.includes(secretClient)) return;
      const reply = await request({ type: 'pick', title: 'One-time resource client secret',
        placeholder: 'Secret for ' + id, options: { password: true, prompt: 'Only for ' + redemption } }, flow.token);
      if (!reply.ok) { flow.cancel(); return; }
      check(printable(reply.value, 2048) && reply.value.trim());
      await flow.confirm('Send the resource secret once?', text + '\nSend the client secret only to ' +
        redemption + '. It will not be saved.', 'Send Once');
      approval = 'secret';
      return reply.value;
    },
    async redeem(url, jag, resourceUrl, requestedScopes, id, secret) {
      checkGrant(resourceUrl, requestedScopes);
      check(approval && url === redemption && id === resourceClient && jag === assertion && Date.now() < deadline &&
        (approval === 'secret' ? !!secret : secret === undefined));
      approval = undefined;
      const result = await exchange(flow, redemption, buildResourceRedemptionBody(id, secret, jag, flow.url, scopes));
      check(!flow.session && Date.now() < deadline && result.token_type?.toLowerCase() === 'bearer' &&
        typeof result.access_token === 'string' && /^[a-zA-Z0-9._~+/-]{1,16384}=*$/.test(result.access_token) &&
        ![identity, loginAccess, assertion, secret].includes(result.access_token) &&
        scopesOf(result.scope).join(' ') === scope && (result.resource === undefined || result.resource === flow.url) &&
        Number.isSafeInteger(result.expires_in) && result.expires_in > 60);
      flow.session = result.access_token;
      flow.expires = Math.min(flow.expires, Date.now() + Math.min(900, result.expires_in) * 1000);
      identity = loginAccess = assertion = undefined;
      return { access_token: flow.session, token_type: 'Bearer', scope, expires_in: result.expires_in };
    },
  };
  return {
    authorizationServer: URI.parse(audience),
    serverMetadata: { issuer: audience, token_endpoint: redemption },
    resourceMetadata: { resource: flow.url, authorization_servers: [audience] },
    scopes, enterpriseManaged: true,
  };
}
