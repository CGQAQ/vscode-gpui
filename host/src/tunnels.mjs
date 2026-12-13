import { randomUUID } from 'node:crypto';
import { address, endpoint, parseEndpoint, listen } from './loopback.mjs';
import { endLease, isLive, startLease } from './tunnel-handles.mjs';
import { createPortAttributes } from './port-attributes.mjs';

const privateOnly = options => (options.public === undefined || options.public === false)
  && (options.privacy === undefined || ['private', 'constantPrivate'].includes(options.privacy));
const webProtocol = value => value === 'http' || value === 'https';
const label = value => typeof value === 'string' ? value.replace(/[\p{C}\p{Zl}\p{Zp}]/gu, ' ').trim().slice(0, 100) : '';
const notices = {
  ignore: 'The port is marked to be ignored. Continue only if you meant to forward it.',
  silent: 'Silent forwarding was suggested. Approval is still required.',
  notify: 'A notification was requested.',
  openBrowser: 'Opening a browser was suggested. No browser will open automatically.',
  openBrowserOnce: 'Opening a browser was suggested. No browser will open automatically.',
  openPreview: 'Opening a preview was suggested. No preview will open automatically.',
};

async function bounded(work, milliseconds) {
  let timer;
  try {
    return await Promise.race([work, new Promise((_, reject) => {
      timer = setTimeout(() => reject(new Error('Port provider timed out.')), milliseconds);
    })]);
  } finally { clearTimeout(timer); }
}

export function createTunnels({ browserNetwork, ext, extensions, configuration, ui, request, send, log, newSource }) {
  const api = ext.ExtHostTunnelService;
  const attributes = createPortAttributes({ api, configuration, newSource, log });
  const owners = new Map(extensions.map(e => [e.identifier.value, e.enabledApiProposals ?? []]));
  const allowed = (id, proposal) => owners.get(id)?.includes(proposal) && /^[\w.-]+$/.test(id);
  const sessions = new Map();
  let provider, menu, stopped = false;
  const active = () => [...sessions.values()].filter(item => item.dto);
  const current = item => sessions.get(item.key) === item;
  const notify = (text, level = 'info') => { if (!stopped) send({ type: 'message', level, text }); };
  const changed = () => { if (!stopped) api.$onDidTunnelsChange().catch(() => log('Cannot publish forwarded ports.')); };

  async function close(item, byProvider = false) {
    if (!current(item)) return;
    sessions.delete(item.key);
    item.source.dispose(true);
    item.listener?.close();
    endLease(item.lease);
    if (item.dto) changed();
    if (item.provider && !byProvider) {
      try { await bounded(api.$closeTunnel(item.remote, true), 2000); }
      catch { notify('The extension did not confirm that the forwarded port closed.', 'warn'); }
    }
  }

  // A provider is independently trusted code. Never silently delegate a
  // requested port, request elevation, publish a public URI or dial it here.
  async function delegate(item, suggestion, protocol) {
    const result = await bounded(api.$forwardPort({
      remoteAddress: item.remote, localAddressPort: suggestion || undefined, label: item.label,
      public: false, privacy: 'private', protocol,
    }, { elevationRequired: false, lease: item.lease }), 10000);
    if (!current(item)) return;
    if (!result || typeof result !== 'object' || !privateOnly(result)
        || (result.protocol !== undefined && !webProtocol(result.protocol))) return;
    const remote = endpoint(result.remoteAddress?.host, result.remoteAddress?.port);
    if (!remote || address(remote) !== item.key) return;
    const local = result.localAddress;
    return typeof local === 'string' ? parseEndpoint(local) : endpoint(local?.host, local?.port);
  }

  async function open(options, requester, parent) {
    if (stopped) return;
    const remote = endpoint(options?.remoteAddress?.host, options?.remoteAddress?.port);
    if (!remote || !privateOnly(options) || (options.protocol !== undefined && !webProtocol(options.protocol))) {
      throw new Error('Only private loopback ports are supported.');
    }
    const suggestion = options.localAddressPort ?? 0;
    if (suggestion !== 0 && (!Number.isInteger(suggestion) || suggestion < 1024 || suggestion > 65535)) {
      throw new Error('Choose an unprivileged local port from 1024 to 65535.');
    }
    const key = address(remote);
    if (sessions.size >= 32) throw new Error('Stop a forwarded port before adding another.');
    if (sessions.has(key) || active().some(item => item.dto.localAddress === key)) {
      throw new Error('This port is already forwarded or under review.');
    }
    const item = { key, remote, requester, source: newSource(parent), lease: randomUUID() };
    sessions.set(key, item);
    try {
      const info = await attributes.describe(remote);
      if (!current(item) || item.source.token.isCancellationRequested) return;
      item.label = label(info.label) || label(options.label);
      const protocol = webProtocol(info.protocol) ? info.protocol : options.protocol ?? 'http';
      const offered = protocol === 'https' && provider?.protocol === false ? undefined : provider;
      const detail = [
        requester ? 'Requested by ' + requester : 'Requested from the Ports command',
        'Destination ' + key, item.label && 'Label: ' + item.label,
        suggestion ? 'Use 127.0.0.1:' + suggestion + ' or a temporary port if busy.' : 'Use a temporary port on 127.0.0.1.',
        'Other programs on this computer can reach the destination through the forwarded port until you stop forwarding or close this workspace.',
        notices[info.action],
        offered && 'Optional extension provider: ' + offered.owner + '. Only choose it if you trust it to handle this traffic and keep it local.',
      ].filter(Boolean).join('\n');
      const buttons = [{ handle: 0, title: 'Cancel', isCloseAffordance: true }, { handle: 1, title: 'Forward Locally' }];
      if (offered) buttons.push({ handle: 2, title: 'Use Extension Provider' });
      const answer = await ui.modalMessage('warn', 'Forward port ' + remote.port + '?', detail, buttons, item.source.token);
      if (!current(item) || item.source.token.isCancellationRequested || (answer !== 1 && answer !== 2)) return;
      startLease(item.lease);
      let local;
      if (answer === 2) {
        if (!offered || offered !== provider) return;
        item.provider = offered;
        local = await delegate(item, suggestion, protocol);
      } else {
        item.listener = listen(remote, suggestion, () => {
          if (current(item)) {
            void close(item);
            notify('Stopped forwarding ' + key + ' after a local listener error.', 'warn');
          }
        });
        local = await item.listener.ready;
      }
      if (!current(item) || item.source.token.isCancellationRequested) return;
      if (!local || local.port < 1024 || sessions.has(address(local))
          || active().some(other => [key, address(local)].includes(other.dto.localAddress))) {
        throw new Error('A distinct private loopback endpoint is required.');
      }
      item.dto = { remoteAddress: remote, localAddress: address(local), public: false, privacy: 'private', protocol };
      changed();
      notify('Forwarding ' + item.dto.localAddress + ' → ' + key + '. Run Ports: Stop Forwarding to close it.');
      return { ...item.dto, lease: item.lease };
    } finally {
      if (!item.dto) await close(item);
    }
  }

  const service = {
    ...attributes.service,
    $openTunnel(options, owner) {
      if (!allowed(owner, 'tunnels')) throw new Error('Missing tunnel permission.');
      return open(options, owner);
    },
    $closeTunnel(remote) {
      const target = endpoint(remote?.host, remote?.port);
      const item = target && sessions.get(address(target));
      if (item && remote.lease === item.lease) return close(item, !!remote.fromProvider);
    },
    $getTunnels() { return active().map(item => item.dto); },
    $hasTunnelProvider() { return !!provider; },
    async $setTunnelProvider(features, enabled) {
      const old = provider;
      const privacy = features?.privacyOptions;
      const supportsPrivate = !privacy?.length || (Array.isArray(privacy) && privacy.some(item => item?.id === 'private'));
      provider = !stopped && enabled && supportsPrivate && allowed(features?.owner, 'tunnelFactory')
        ? { owner: features.owner, protocol: features.protocol !== false } : undefined;
      if (old) await Promise.all([...sessions.values()].filter(item => item.provider === old).map(item => close(item)));
    },
  };

  async function pick(source, title, placeholder, items) {
    const reply = await request({ type: 'pick', title, placeholder, items,
      options: { matchDescription: true, matchDetail: true } }, source.token);
    if (source.token.isCancellationRequested || !reply.ok) return;
    return items ? Number.isInteger(reply.value) ? reply.value : undefined : reply.value;
  }

  async function forward(source) {
    const title = 'Forward a Port';
    let candidates = [];
    try {
      candidates = (await bounded(attributes.suggestions(), 3000)).filter(p => !sessions.has(address(p)));
    } catch { log('Port suggestions unavailable. Enter a port manually.'); }
    let remoteAddress;
    if (candidates.length) {
      const choice = await pick(source, title, 'Choose a candidate to review', [
        { handle: 0, label: 'Enter a port...' },
        ...candidates.map((p, i) => ({ handle: i + 1, label: address(p) })),
      ]);
      if (choice === undefined) return;
      remoteAddress = candidates[choice - 1];
    }
    if (!remoteAddress) {
      const value = await pick(source, title, 'Enter a port or loopback address such as 127.0.0.1:3000');
      if (value === undefined) return;
      remoteAddress = parseEndpoint(typeof value === 'string' ? value.trim() : '', true);
      if (!remoteAddress) return notify('Enter a loopback port from 1 to 65535.', 'warn');
    }
    if (!source.token.isCancellationRequested) await open({ remoteAddress }, undefined, source.token);
  }

  async function manage(source, mode) {
    const verify = mode === 'verify';
    const list = active().filter(item => !verify || (item.listener && !item.provider && item.dto.protocol === 'http'));
    if (verify && !list.length) return notify('Forward a local HTTP port before verifying a browser connection.');
    if (!list.length) return notify('No ports are forwarded in this window.');
    const title = verify ? 'Verify Browser Connection' : mode === 'stop' ? 'Stop Forwarding' : mode === 'copy' ? 'Copy Local Address' : 'Forwarded Ports';
    const choice = await pick(source, title, 'Choose a forwarded port', list.map((item, handle) => ({
      handle, label: item.dto.localAddress + ' → ' + item.key, description: item.label,
      detail: (item.requester ?? 'Manual') + ' · ' + (item.provider?.owner ?? 'Local forwarding'),
    })));
    const item = list[choice];
    if (!item || !current(item)) return;
    if (verify) {
      const subscription = item.source.token.onCancellationRequested(() => source.cancel());
      const live = () => current(item) && isLive(item.lease);
      try {
        const result = await browserNetwork.verify(item, source, live);
        if (result && live() && !source.token.isCancellationRequested) notify(result);
      } finally { subscription.dispose(); }
      return;
    }
    if (!mode) {
      const operation = await pick(source, item.dto.localAddress, 'Choose an action', [
        { handle: 0, label: 'Copy Local Address' }, { handle: 1, label: 'Stop Forwarding' },
      ]);
      if (operation === undefined || !current(item)) return;
      mode = operation === 1 ? 'stop' : 'copy';
    }
    if (mode === 'stop') {
      await close(item);
      notify('Stopped forwarding ' + item.key + '.');
    } else {
      await ui.writeClipboard(item.dto.localAddress, source.token);
    }
  }

  function command(action) {
    return async () => {
      if (stopped) return;
      menu?.cancel();
      const source = menu = newSource();
      try { await action(source); }
      catch (error) { if (!source.token.isCancellationRequested) notify(error.message, 'warn'); }
      finally {
        if (menu === source) menu = undefined;
        source.dispose();
      }
    };
  }

  function reset() {
    menu?.cancel();
    menu = undefined;
    attributes.reset();
    return Promise.all([...sessions.values()].map(item => close(item)));
  }

  return {
    service,
    commands: new Map([
      ['codeGPUI.ports.verifyBrowserConnection', command(source => manage(source, 'verify'))],
      ['remote.tunnel.forwardCommandPalette', command(forward)],
      ['~remote.forwardedPorts.focus', command(source => manage(source))],
      ['remote.tunnel.closeCommandPalette', command(source => manage(source, 'stop'))],
      ['remote.tunnel.copyAddressCommandPalette', command(source => manage(source, 'copy'))],
    ]),
    reset,
    shutdown() {
      stopped = true;
      provider = undefined;
      return reset();
    },
  };
}
