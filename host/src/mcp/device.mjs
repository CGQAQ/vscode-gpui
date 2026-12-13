import { randomUUID } from 'node:crypto';
import { raceCancellationError } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { authorize, clientId, metadata, registerClient } from './authorization.mjs';
import { check } from './review.mjs';

// A local inspection and the pinned HTTP transport share the same host
// process. Bind their private state to a numeric transport handle. The
// extension API has no operation to select an inspection or its provider.
const inspections = new Map();
const providers = new Map();
const cancel = { handle: 0, title: 'Cancel', isCloseAffordance: true };
const yes = title => ({ handle: 1, title });
const address = components => URI.revive(components).toString(true);

// Three pinned authentication prompts do not carry a provider ID. Serialize
// the registration and device grant that can generate these prompts.
let signingIn;

export function canChallenge(id, url, init) {
  const flow = inspections.get(id);
  if (!flow || flow.started || flow.closing || flow.url !== url || init?.method !== 'POST' ||
      new Headers(init.headers).has('Authorization')) return false;
  // A late notification or the DELETE used to end a session must never
  // start an interactive grant after inspection has completed.
  try { return JSON.parse(new TextDecoder().decode(init.body)).method === 'initialize'; }
  catch { return false; }
}

export async function discoverDevice(id, url, headers) {
  const flow = inspections.get(id);
  check(flow && !flow.started && !flow.closing && flow.url === url);
  flow.started = true;
  flow.deadline(15 * 60 * 1000);
  flow.metadata = await metadata(flow, headers);
  return flow.metadata;
}

// Called by the native NodeDynamicAuthProvider instead of the general-purpose
// device flow. The host still owns the provider, progress and session events.
export async function deviceGrant(provider, scopes, token) {
  const flow = providers.get(provider.id);
  check(flow && signingIn === flow && provider.clientId === flow.clientId &&
    flow.metadata.scopes.join(' ') === scopes.join(' '));
  try { return await authorize(flow, provider, token); }
  catch { throw new Error('Device authorization did not complete.'); }
}

export function createDeviceAuth({ ext, ui, request, verify }) {
  const auth = ext.ExtHostAuthentication;
  function start(id, job) {
    const { endpoint, launch } = job.review;
    if (!endpoint?.startsWith('https://') || launch.authentication || launch.headers.length) return false;
    const source = new CancellationTokenSource(job.token);
    const flow = {
      source, token: source.token,
      url: endpoint, owner: 'Extension ' + job.provider.owner, job,
      providerId: '__mcp_' + randomUUID(), abort: new AbortController(),
      cancel: () => job.source.cancel(), deadline: ms => job.deadline?.(ms),
      async verify() {
        check(inspections.get(id) === flow && !flow.abort.signal.aborted);
        await verify(job);
        check(inspections.get(id) === flow && !flow.abort.signal.aborted);
      },
      async prompt(title, detail, buttons) {
        await flow.verify();
        const answer = await raceCancellationError(
          ui.modalMessage('warn', title, detail, [cancel, ...buttons], flow.token), flow.token);
        await flow.verify();
        if (!answer) flow.cancel();
        return answer;
      },
      async confirm(title, detail, label) {
        check(await flow.prompt(title, detail, [yes(label)]) === 1);
      },
    };
    flow.listener = flow.token.onCancellationRequested(() => flow.abort.abort());
    inspections.set(id, flow);
    return true;
  }

  function closing(id) {
    const flow = inspections.get(id);
    if (!flow) return;
    flow.closing = true;
    // DELETE may reuse the active grant, but cannot start or resume a prompt.
    if (!flow.approved) flow.source.cancel();
  }

  async function finish(id) {
    const flow = inspections.get(id);
    if (!flow) return;
    inspections.delete(id);
    flow.source.dispose(true);
    flow.listener.dispose();
    flow.session = undefined;
    providers.delete(flow.providerId);
    if (flow.signing) {
      // Registration may still be in its callback, and unregister queues on
      // the provider sequencer. Cancel outstanding I/O and prompts first.
      await flow.signing.catch(() => {});
      await auth.$onDidUnregisterAuthenticationProvider(flow.providerId);
    }
  }

  async function signIn(flow) {
    check(!signingIn);
    signingIn = flow;
    providers.set(flow.providerId, flow);
    const { authorizationServer, serverMetadata, resourceMetadata, scopes } = flow.metadata;
    try {
      const providerId = await auth.$registerDynamicAuthProvider(authorizationServer, serverMetadata,
        resourceMetadata, undefined, undefined, [], flow.providerId);
      await flow.verify();
      check(flow.registered && providerId === flow.providerId);
      const created = await auth.$createSession(providerId, scopes, {});
      await flow.verify();
      // Do not trigger silent refresh. We only accept the exact session from
      // this grant, observed both by the provider and the token-store event.
      const sessions = await auth.$getSessions(providerId, undefined, {});
      await flow.verify();
      check(sessions.length === 1 && sessions[0].accessToken === created.accessToken &&
        sessions[0].id === created.id && created.scopes.join(' ') === scopes.join(' ') &&
        flow.session === created.accessToken && Date.now() < flow.expires);
      await flow.confirm('Share account access with this MCP server?', flow.owner + '\n' + flow.details +
        '\nSend the access token only to this server for this inspection. No refresh token will be kept.', 'Allow Once');
      flow.approved = true;
      flow.deadline(30000);
    } finally {
      signingIn = undefined;
    }
  }

  async function getToken(id, details, options) {
    const flow = inspections.get(id);
    try {
      check(flow?.metadata && !details.enterpriseManaged && !details.clientId && !options?.forceNewRegistration);
      const { authorizationServer, serverMetadata, scopes } = flow.metadata;
      check(address(details.authorizationServer) === address(authorizationServer) &&
        details.resourceMetadata?.resource === flow.url &&
        details.authorizationServerMetadata?.issuer === serverMetadata.issuer &&
        details.scopes?.join(' ') === scopes.join(' '));
      await flow.verify();
      if (!flow.signing) {
        check(!flow.closing && !options?.errorOnUserInteraction);
        flow.signing = signIn(flow);
      }
      await flow.signing;
      await flow.verify();
      check(flow.session && Date.now() < flow.expires);
      return flow.session;
    } catch {
      if (flow && !flow.closing && !flow.job.token.isCancellationRequested) {
        flow.job.authFailure = true;
        flow.cancel();
      }
      return undefined;
    }
  }

  const service = {
    async $promptForClientRegistration(server) {
      const flow = signingIn;
      check(flow && address(flow.metadata.authorizationServer) === address(URI.parse(server)) &&
        (!flow.registered || flow.replacing));
      const buttons = [yes('Enter Client ID')];
      if (flow.registration && !flow.replacing) buttons.push({ handle: 2, title: 'Register Public Client' });
      const choice = await flow.prompt('Choose a public device client', flow.details +
        (buttons.length > 1 ? '\nRegistering creates a public client at ' + flow.registration + '.' : '') +
        '\nUse a public client ID for device sign-in. Never enter a secret.', buttons);
      if (!choice) return;
      let value;
      if (choice === 2) {
        value = await registerClient(flow);
      } else {
        const input = await request({ type: 'pick', title: 'Public device client ID',
          placeholder: 'Public client ID for ' + flow.metadata.serverMetadata.issuer, options: {} }, flow.token);
        if (!input.ok) { flow.cancel(); return; }
        value = clientId(input.value);
      }
      await flow.verify();
      check(!flow.replacing || value !== flow.clientId);
      flow.pendingId = value;
      return { clientId: value };
    },
    async $registerDynamicAuthenticationProvider(details) {
      const flow = providers.get(details.id);
      check(flow && signingIn === flow && !flow.registered && !details.clientSecret &&
        details.clientId === flow.pendingId &&
        address(details.authorizationServer) === address(flow.metadata.authorizationServer) &&
        address(details.resourceServer) === address(URI.parse(flow.url)));
      await flow.verify();
      flow.clientId = flow.pendingId;
      flow.pendingId = undefined;
      flow.registered = true;
    },
    $sendDidChangeDynamicProviderInfo({ providerId, clientId, clientSecret, authorizationServer, label }) {
      const flow = providers.get(providerId);
      if (!flow) return;
      if (flow !== signingIn || !flow.registered || !flow.replacing || clientSecret || authorizationServer ||
          label || !clientId || flow.pendingId !== clientId) return flow.cancel();
      flow.clientId = clientId;
      flow.pendingId = undefined;
      flow.session = undefined;
      flow.replacing = false;
    },
    $setSessionsForDynamicAuthProvider(id, client, tokens) {
      const flow = providers.get(id);
      if (!flow) return;
      const token = tokens?.[0];
      if (!flow.registered || client !== flow.clientId || tokens?.length !== 1 || !token?.access_token ||
          flow.session || signingIn !== flow || token.scope !== flow.metadata.scopes.join(' ') ||
          token.refresh_token || token.id_token || Date.now() >= flow.expires) {
        flow.session = undefined;
        flow.cancel();
        return;
      }
      flow.session = token.access_token;
    },
    async $showContinueNotification(message) {
      const flow = signingIn;
      if (!flow?.retry || message !== flow.retry) return false;
      return 1 === await flow.prompt(message, flow.details, [yes('Continue')]);
    },
    async $showDeviceCodeModal(user, page) {
      const flow = signingIn;
      const code = flow?.code;
      if (!code || code.user !== user || code.page !== page || Date.now() >= code.expires) return false;
      const instructions = 'Open ' + page + '\nEnter the one-time code ' + user +
        '\nOnly approve the request you started for ' + flow.url + '. Never share this code.';
      const answer = await flow.prompt('Sign in on the provider’s site', instructions,
        [yes('Open Page'), { handle: 2, title: 'I Entered the Code' }]);
      if (!answer || Date.now() >= code.expires) return false;
      if (answer === 1) {
        check((await request({ type: 'openExternal', url: page }, flow.token)).ok);
        await flow.confirm('Complete device sign-in', instructions, 'Continue');
      }
      return true;
    },
  };
  return { start, closing, finish, getToken, service };
}
