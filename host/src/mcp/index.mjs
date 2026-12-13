import { raceCancellationError } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { McpConnectionState as State, McpServerTransportType as Transport } from 'vs/workbench/contrib/mcp/common/mcpTypes.js';
import { localProgressId } from '../ui-native.mjs';
import { check, printable, publicDefinition, review } from './review.mjs';
import { connection } from './protocol.mjs';
import { trackStops } from './shutdown.mjs';
import { shutdownMcpChildren } from './transport.mjs';
import { createDeviceAuth } from './device.mjs';

const list = 'workbench.mcp.listServer', stop = 'workbench.mcp.stopServer';
const cancelButton = { handle: 0, title: 'Cancel', isCloseAffordance: true };

export function createMcp({ ext, workspace, extensions, configuration, activate, request, send, ui, accounts, enabled, trusted }) {
  const api = ext.ExtHostMcp;
  const device = createDeviceAuth({ ext, ui, request, verify, configuration });
  const stops = trackStops(id => api.$stopMcp(id));
  const progress = ui.services.MainThreadProgress;
  const owners = new Map(), providers = new Map(), sessions = new Map();
  let pending, sequence = 0;
  for (const extension of extensions) {
    const owner = extension.identifier.value;
    const manifest = extension.contributes?.mcpServerDefinitionProviders;
    if (extension.isBuiltin || !Array.isArray(manifest) || !/^[\w.-]+$/.test(owner)) continue;
    for (const item of manifest) {
      if (!item || typeof item !== 'object') continue;
      const { id, when } = item;
      if (typeof id === 'string' && printable(id) && id.trim()) owners.set(owner.toLowerCase() + '/' + id, { id, owner, when });
    }
  }
  const commands = owners.size ? [
    { id: list, title: 'MCP: List Servers and Inspect Capabilities...' },
    { id: stop, title: 'MCP: Stop Server Inspection' },
  ] : [];
  const notify = text => send({ type: 'message', level: 'warn', text });
  const warnStop = () => notify('MCP server shutdown was not confirmed. It may still be running. Retry with MCP: Stop Server Inspection.');
  function cancel() { pending?.source.cancel(); }
  function registered() {
    return [...providers.values()].filter(p => enabled(p.when));
  }
  function publish() {
    const definitions = registered().flatMap(p => p.servers.map(s => s.public));
    api.$onDidChangeMcpServerDefinitions(definitions).catch(() => {});
  }
  function remove(id) {
    if (!providers.delete(id)) return;
    if (pending?.provider?.key === id) cancel();
    publish();
  }
  function update(collection, definitions) {
    const key = collection.id;
    const declaration = owners.get(key);
    if (!declaration || declaration.owner !== collection.extensionId) return;
    if (pending?.provider?.key === key) cancel();
    if (!Array.isArray(definitions) || definitions.length > 256) return remove(key);
    const servers = [];
    for (const server of definitions) {
      try {
        check(printable(server.label) && server.label.trim());
        if (collection.canResolveLaunch) check(definitions.filter(s => s?.label === server.label).length === 1);
        servers.push({ ...server, public: publicDefinition(server) });
      } catch { /* Invalid entries cannot block the rest of a collection. */ }
    }
    providers.set(key, { ...declaration, key, resolve: collection.canResolveLaunch, servers });
    publish();
  }
  function current(job) {
    return pending === job && !job.token.isCancellationRequested &&
      (!job.provider || (providers.get(job.provider.key) === job.provider && enabled(job.provider.when))) &&
      (!job.auth || job.auth.valid());
  }
  async function verify(job) {
    const approved = () => current(job) && (!job.enterpriseCurrent || job.enterpriseCurrent());
    check(approved() && await trusted());
    if (job.review) await job.review.verify();
    check(approved());
  }
  async function bounded(job, title, operation) {
    const id = job.progress = localProgressId();
    progress.$startProgress(id, { title, cancellable: true });
    let timer;
    job.deadline = ms => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        if (current(job)) notify('MCP inspection timed out.');
        job.source.cancel();
      }, ms);
    };
    job.deadline(30000);
    try { return await raceCancellationError(operation(), job.token); }
    finally {
      clearTimeout(timer);
      job.deadline = undefined;
      progress.$progressEnd(id);
      job.progress = undefined;
    }
  }
  async function inspect(job, server) {
    await verify(job);
    const id = ++sequence;
    const interactive = device.start(id, job);
    const client = connection(api, id, job.token);
    sessions.set(id, { job, client });
    stops.track(id);
    // Re-evaluate trust, policy, account and filesystem identities even while
    // waiting for a silent server. HTTP also verifies each individual fetch.
    let checking = false;
    const guard = setInterval(async () => {
      if (checking) return;
      checking = true;
      try { await verify(job); }
      catch { job.source.cancel(); }
      finally { checking = false; }
    }, 500);
    try {
      return await bounded(job, 'Inspecting MCP server · ' + server.label, () =>
        client.inspect({ launch: job.review.launch, defaultCwd: job.folder.uri, errorOnUserInteraction: !interactive }));
    } finally {
      clearInterval(guard);
      device.closing(id);
      client.finish();
      try {
        if (!await stops.close(id)) {
          job.source.cancel();
          warnStop();
        }
      }
      finally {
        sessions.delete(id);
        job.auth = undefined;
        await device.finish(id);
      }
    }
  }

  async function run(id) {
    cancel();
    if (id === stop) {
      for (const handle of stops.unconfirmed) if (!await stops.close(handle)) warnStop();
      return;
    }
    if (stops.unconfirmed.length) return warnStop();
    const source = new CancellationTokenSource();
    const token = source.token;
    const job = pending = { source, token };
    async function pick(title, placeholder, items) {
      const reply = await request({ type: 'pick', title, placeholder, options: { matchDescription: true, matchDetail: true },
        items: items.map((item, handle) => ({ handle, ...item })) }, token);
      if (current(job) && reply.ok && Number.isSafeInteger(reply.value)) return reply.value;
    }
    async function approve(title, details, action) {
      return 1 === await ui.modalMessage('warn', title, details,
        [cancelButton, { handle: 1, title: action }], token) && current(job);
    }
    let failure = 'MCP inspection requires a trusted local workspace.';
    try {
      await verify(job);
      const folders = workspace.folders.filter(f => f.uri.scheme === 'file');
      check(folders.length);
      failure = 'MCP server discovery failed.';
      await bounded(job, 'Discovering extension MCP servers', async () => {
        const events = new Set([...owners.values()].filter(o => enabled(o.when)).map(o => 'onMcpCollection:' + o.id));
        for (const event of events) {
          if (!current(job)) return;
          await activate(event);
        }
        await api.$waitForInitialCollectionProviders();
      });
      if (!current(job)) return;
      const entries = registered().flatMap(provider => provider.servers.map(server => ({ provider, server })));
      if (!entries.length) return notify('No extension MCP servers are available.');
      const selected = entries[await pick('MCP Servers', 'Choose a server to review before starting',
        entries.map(({ server, provider }) => ({ label: server.label, description: provider.owner,
          detail: server.launch.type === Transport.HTTP ? 'HTTP' : 'Local process' })))];
      if (!selected) return;
      const { server, provider } = selected;
      job.provider = provider;
      if (!current(job)) return notify('The MCP server list changed. Choose a server again.');
      job.folder = folders.length === 1 ? folders[0] : folders[await pick('MCP Workspace', 'Choose a trusted folder',
        folders.map(f => ({ label: f.name, description: f.uri.fsPath })))];
      if (!job.folder || !current(job)) return;
      await verify(job);
      const owner = 'Extension ' + provider.owner + '\nServer ' + server.label;
      let launch = server.launch;
      if (provider.resolve) {
        if (!await approve('Resolve MCP server details?', owner + '\nThe extension may prompt for additional input. You will review the resolved launch separately.', 'Resolve')) return;
        await verify(job);
        launch = await bounded(job, 'Resolving MCP server · ' + server.label,
          () => api.$resolveMcpLaunch(provider.key, server.label, token));
        if (!launch || !current(job)) return;
      }
      failure = 'Cannot approve this MCP launch. Check its paths, environment, transport and MCP access settings.';
      job.review = await review(api, configuration, job.folder, server.label, launch);
      await verify(job);
      if (!await approve('Start this MCP server once?', owner + '\n' + job.review.details +
        '\nOnly list capabilities, then stop. No tools will be called.', 'Start Once')) return;
      await verify(job);
      const auth = job.review.launch.authentication;
      if (auth) {
        failure = 'No approved authentication session is available for this server.';
        job.auth = await raceCancellationError(accounts.mcpSession(auth.providerId, auth.scopes, job.review.endpoint, token), token);
        if (!current(job)) return;
        check(job.auth);
      }
      failure = 'Could not inspect this MCP server. Check its configuration and MCP protocol support.';
      const results = await inspect(job, server);
      await verify(job);
      const item = results[await pick('MCP Capabilities · ' + server.label,
        'Server stopped · Select an entry to view its details', results)];
      if (item) await ui.modalMessage('info', item.label, [item.description, item.detail].filter(Boolean).join('\n'),
        [{ handle: 0, title: 'Close', isCloseAffordance: true }], token);
    } catch {
      if (job.authFailure && pending === job) notify('Device authorization failed. Check the provider and approved scopes.');
      else if (current(job)) notify(failure);
    }
    finally {
      if (pending === job) pending = undefined;
      source.dispose(true);
    }
  }

  return {
    commands, handles: id => commands.some(command => command.id === id),
    run, cancel, authentication: device.service,
    shutdown() {
      cancel();
      shutdownMcpChildren();
    },
    cancelProgress(id) {
      if (!Number.isSafeInteger(id) || pending?.progress !== id) return false;
      cancel();
      return true;
    },
    service: {
      $upsertMcpCollection: update, $deleteMcpCollection: remove,
      $getTokenFromServerMetadata: device.getToken,
      $onDidChangeState(id, state) {
        if (state.state === State.Kind.Stopped) stops.confirm(id);
        sessions.get(id)?.client.state(state);
      },
      $onDidReceiveMessage(id, message) { sessions.get(id)?.client.message(message); },
      $onDidPublishLog(id, level) { sessions.get(id)?.client.log(level); },
      async $checkMcpServerAllowed(id, url) {
        try {
          const { job } = sessions.get(id);
          check(job.review.endpoint && job.review.endpoint === new URL(url).href);
          await verify(job);
          return;
        } catch { return 'Destination or session is no longer approved.'; }
      },
      async $getTokenForProviderId(id, providerId, scopes, options) {
        const job = sessions.get(id)?.job;
        try {
          const auth = job.review.launch.authentication;
          check(!options?.forceNewRegistration && auth.providerId === providerId &&
            JSON.stringify(scopes) === JSON.stringify(auth.scopes));
          await verify(job);
          return job.auth.accessToken;
        } catch { job?.source.cancel(); }
      },
    },
  };
}
