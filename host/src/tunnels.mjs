import { randomUUID } from 'node:crypto';
import { address, endpoint, parseEndpoint, listen } from './loopback.mjs';
import { endLease, isLive, startLease } from './tunnel-handles.mjs';
import { createPortAttributes } from './port-attributes.mjs';

const privateOnly = options => (options.public === undefined || options.public === false)
  && (options.privacy === undefined || ['private', 'constantPrivate'].includes(options.privacy));
const view = '~remote.forwardedPorts.focus';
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

// What VS Code takes for a row of the Ports view, and what extensions get for a port.
function targetOf(value) {
  if (value?.tunnelType && value.remoteHost && value.source) return endpoint(value.remoteHost, value.remotePort);
  if (value?.tunnelRemoteHost && value.tunnelRemotePort) return endpoint(value.tunnelRemoteHost, value.tunnelRemotePort);
}

async function bounded(work, milliseconds) {
  let timer;
  try {
    return await Promise.race([work, new Promise((_, reject) => {
      timer = setTimeout(() => reject(new Error('Port provider timed out.')), milliseconds);
    })]);
  } finally { clearTimeout(timer); }
}

export function createTunnels({ browserNetwork, ext, extensions, configuration, ui, request, send, log, newSource, saveSetting, visit, preview }) {
  const api = ext.ExtHostTunnelService;
  const attributes = createPortAttributes({ api, configuration, newSource, log });
  const owners = new Map(extensions.map(e => [e.identifier.value, e.enabledApiProposals ?? []]));
  const allowed = (id, proposal) => owners.get(id)?.includes(proposal) && /^[\w.-]+$/.test(id);
  const sessions = new Map();
  let provider, menu, rows, stopped = false;
  const active = () => [...sessions.values()].filter(item => item.dto);
  const current = item => sessions.get(item.key) === item;
  const notify = (text, level = 'info') => { if (!stopped) send({ type: 'message', level, text }); };
  // The rows of the Ports view.
  const publish = () => {
    send({ type: 'ports', ports: active().map(item => ({
      key: item.key, port: item.remote.port, label: item.label ?? '', address: item.dto.localAddress,
      protocol: item.dto.protocol, origin: item.requester ?? 'User Forwarded', menus: rows?.numbers(item),
    })).sort((a, b) => a.port - b.port || (a.key < b.key ? -1 : 1)) });
    rows?.flush();
  };
  const changed = () => {
    if (stopped) return;
    publish();
    api.$onDidTunnelsChange().catch(() => log('Cannot publish forwarded ports.'));
  };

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

  // `known` is the answer to an earlier review of the same port.
  async function open(options, requester, parent, known) {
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
      item.label = label(known?.label) || label(info.label) || label(options.label);
      item.asked = options.protocol;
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
      const reviewed = known && (known.answer !== 2 || (offered && known.provider === offered));
      const answer = reviewed ? known.answer : await ui.modalMessage('warn', 'Forward port ' + remote.port + '?', detail, buttons, item.source.token);
      if (!current(item) || item.source.token.isCancellationRequested || (answer !== 1 && answer !== 2)) return;
      item.answer = answer;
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
    // The view opens behind the question.
    void show();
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

  // The window shows an input in a row of the Ports view.
  async function edit(source, kind, item, value) {
    const reply = await request({ type: 'portInput', kind, key: item?.key, value }, source.token);
    if (!source.token.isCancellationRequested && reply.ok && typeof reply.value === 'string') return reply.value.trim();
  }

  async function forwardInline(source) {
    const remoteAddress = parseEndpoint(await edit(source, 'new', undefined, ''), true);
    if (remoteAddress) await open({ remoteAddress }, undefined, source.token);
  }

  async function rename(source, item) {
    const before = item.label || String(item.remote.port);
    const value = await edit(source, 'label', item, before);
    if (value === undefined || value === before || !current(item)) return;
    item.label = label(value);
    publish();
    return { port: item.remote.port, label: item.label };
  }

  async function move(source, item) {
    const value = await edit(source, 'localPort', item, '');
    if (!value || !current(item)) return;
    const { remote, asked, requester, answer, provider: by } = item;
    await close(item);
    const localAddressPort = Number(value);
    const dto = await open({ remoteAddress: remote, localAddressPort, protocol: asked }, requester, source.token,
      { answer, provider: by, label: item.label });
    const port = dto && parseEndpoint(dto.localAddress)?.port;
    if (localAddressPort && port && port !== localAddressPort) {
      notify('The local port ' + value + ' is not available. Port number ' + port + ' has been used instead', 'warn');
    }
  }

  // The choice stays in the user settings, for this port in every window.
  async function setProtocol(item, protocol) {
    const setting = 'remote.portsAttributes', port = String(item.remote.port);
    const mine = configuration.userLocal.getValue(setting) ?? {};
    await saveSetting(setting, { ...mine, [port]: { ...mine[port], protocol } });
  }

  function settingsChanged() {
    let some = false;
    for (const item of active()) {
      const info = attributes.setting(item.remote) ?? {};
      const protocol = webProtocol(info.protocol) ? info.protocol : item.asked ?? 'http';
      const text = label(info.label) || item.label;
      if (protocol === item.dto.protocol && text === item.label) continue;
      some = true;
      item.label = text;
      item.dto = { ...item.dto, protocol };
    }
    if (some) changed();
  }

  const link = item => item.dto.protocol + '://' + item.dto.localAddress;
  const browse = (item, guest) => visit(link(item), !guest);

  async function chooseToOpen(source, guest) {
    const list = active(), last = list.length;
    const chosen = await pick(source, 'Open Port in Browser', 'Choose the port to open', [
      ...list.map((item, handle) => ({ handle, label: item.dto.localAddress + ' → ' + item.key, description: item.label })),
      { handle: last, label: last ? 'Open the Ports view...'
        : 'No ports currently forwarded. Open the Ports view to get started.' },
    ]);
    if (chosen === last) return show();
    if (list[chosen] && current(list[chosen])) return browse(list[chosen], guest);
  }
  const show = () => request({ type: 'nativeCommand', id: view });

  async function manage(source, mode) {
    const verify = mode === 'verify';
    const list = active().filter(item => !verify || (item.listener && !item.provider && item.dto.protocol === 'http'));
    if (verify && !list.length) return notify('Forward a local HTTP port before verifying a browser connection.');
    if (!list.length) return notify('No ports are forwarded in this window.');
    const title = verify ? 'Verify Browser Connection' : mode === 'stop' ? 'Stop Forwarding' : 'Copy Local Address';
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
    await (mode === 'stop' ? stop(item) : copy(source, item));
  }

  const copy = (source, item) => ui.writeClipboard(item.dto.localAddress, source.token);
  async function stop(item) {
    await close(item);
    notify('Stopped forwarding ' + item.key + '.');
  }

  function command(action) {
    return async (arg, guest = false) => {
      if (stopped) return;
      menu?.cancel();
      const source = menu = newSource();
      try { return await action(source, arg, guest); }
      catch (error) { if (!source.token.isCancellationRequested) notify(error.message, 'warn'); }
      finally {
        if (menu === source) menu = undefined;
        source.dispose();
      }
    };
  }

  // Without a row from a menu or an extension, the selected one is meant.
  function forRow(action) {
    return command(async (source, arg, guest) => {
      const target = targetOf(arg);
      let item = target && sessions.get(address(target));
      if (!target) {
        const reply = await request({ type: 'portInput', kind: 'selected' }, source.token);
        item = reply.ok ? sessions.get(reply.value) : undefined;
      }
      if (item?.dto && !source.token.isCancellationRequested) return action(source, item, guest);
    });
  }

  function reset() {
    menu?.cancel();
    menu = undefined;
    attributes.reset();
    return Promise.all([...sessions.values()].map(item => close(item)));
  }

  return {
    service, settingsChanged,
    /** What extensions add to the rows of the view. */
    useRows(make) { rows = make(key => active().find(item => item.key === key)); },
    commands: new Map([
      ['codeGPUI.ports.verifyBrowserConnection', command(source => manage(source, 'verify'))],
      ['remote.tunnel.forwardCommandPalette', command(forward)],
      ['remote.tunnel.forwardInline', command(forwardInline)],
      ['remote.tunnel.label', forRow(rename)],
      ['remote.tunnel.changeLocalPort', forRow(move)],
      ['remote.tunnel.closeInline', forRow((_, item) => stop(item))],
      ['remote.tunnel.copyAddressInline', forRow(copy)],
      ['remote.tunnel.open', forRow((_, item, guest) => browse(item, guest))],
      ['remote.tunnel.openPreview', forRow((_, item) => preview(link(item)))],
      ['remote.tunnel.openCommandPalette', command((source, _, guest) => chooseToOpen(source, guest))],
      ['remote.tunnel.setProtocolHttp', forRow((_, item) => setProtocol(item, 'http'))],
      ['remote.tunnel.setProtocolHttps', forRow((_, item) => setProtocol(item, 'https'))],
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
