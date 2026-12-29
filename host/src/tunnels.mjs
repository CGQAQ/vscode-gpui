import { randomUUID } from 'node:crypto';
import { address, endpoint, parseEndpoint, listen } from './loopback.mjs';
import { createPortAttributes } from './port-attributes.mjs';
import { createTunnelCommands } from './tunnel-commands.mjs';
import { endLease, startLease } from './tunnel-handles.mjs';
import { say } from './words.mjs';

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

export function createTunnels({ browserNetwork, ext, extensions, configuration, ui, request, send, log, newSource, saveSetting, visit, preview }) {
  const api = ext.ExtHostTunnelService;
  const attributes = createPortAttributes({ api, configuration, newSource, log });
  const owners = new Map(extensions.map(e => [e.identifier.value, e.enabledApiProposals ?? []]));
  const allowed = (id, proposal) => owners.get(id)?.includes(proposal) && /^[\w.-]+$/.test(id);
  const sessions = new Map();
  let provider, rows, stopped = false;
  const active = () => [...sessions.values()].filter(item => item.dto);
  const current = item => sessions.get(item.key) === item;
  const notify = (text, level = 'info') => { if (!stopped) send({ type: 'message', level, text }); };
  // The rows of the Ports view.
  const publish = () => {
    send({ type: 'ports', ports: active().map(item => ({
      key: item.key, port: item.remote.port, label: item.label ?? '', address: item.dto.localAddress,
      protocol: item.dto.protocol, origin: item.requester ?? say('User Forwarded'), menus: rows?.numbers(item),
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
    const item = {
      key, remote, requester, source: newSource(parent), lease: randomUUID(),
      get detail() { return (requester ?? say('Manual')) + ' · ' + (item.provider?.owner ?? 'Local forwarding'); },
    };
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
      const buttons = [{ handle: 0, title: say('Cancel'), isCloseAffordance: true }, { handle: 1, title: 'Forward Locally' }];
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

  async function suggestions() {
    const found = await bounded(attributes.suggestions(), 3000);
    return found.filter(p => !sessions.has(address(p))).map(p => ({ label: address(p), address: p }));
  }

  function rename(item, value) {
    item.label = label(value);
    publish();
    return item.label;
  }

  async function move(item, localAddressPort, source) {
    const { remote, asked, requester, answer, provider: by } = item;
    await close(item);
    const dto = await open({ remoteAddress: remote, localAddressPort, protocol: asked }, requester, source.token,
      { answer, provider: by, label: item.label });
    return dto && parseEndpoint(dto.localAddress)?.port;
  }

  const commands = createTunnelCommands({
    ui, request, notify, log, newSource, browserNetwork, visit, preview, saveSetting, configuration, candidates: suggestions,
    ports: {
      active, current, close, rename, move,
      find({ host, port }) {
        const target = endpoint(host, port);
        return target && sessions.get(address(target));
      },
      parse: text => parseEndpoint(text, true),
      open: (options, source) => open(options, undefined, source.token),
    },
    words: {
      choose: 'Choose a candidate to review', enter: 'Enter a port or loopback address such as 127.0.0.1:3000',
      wrong: 'Enter a loopback port from 1 to 65535.', stopped: true,
    },
  });

  function reset() {
    commands.cancel();
    attributes.reset();
    return Promise.all([...sessions.values()].map(item => close(item)));
  }

  return {
    service, settingsChanged,
    /** What extensions add to the rows of the view. */
    useRows(make) { rows = make(key => active().find(item => item.key === key)); },
    commands: commands.all,
    reset,
    shutdown() {
      stopped = true;
      commands.stop();
      provider = undefined;
      return reset();
    },
  };
}
