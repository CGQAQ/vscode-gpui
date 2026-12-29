// The commands of the Ports view, for the ports of this computer and for those
// of the one that has the folder of the window.
import { isLive } from './tunnel-handles.mjs';
import { say } from './words.mjs';

const view = '~remote.forwardedPorts.focus';

// What VS Code takes for a row of the Ports view, and what extensions get for a port.
function targetOf(value) {
  if (value?.tunnelType && value.remoteHost && value.source) return { host: value.remoteHost, port: value.remotePort };
  if (value?.tunnelRemoteHost && value.tunnelRemotePort) return { host: value.tunnelRemoteHost, port: value.tunnelRemotePort };
}

/** `ports` has the ports and knows how to forward one, and `candidates` finds what could be forwarded. */
export function createTunnelCommands({ ports, candidates, words, ui, request, notify, log, newSource, browserNetwork, visit, preview, saveSetting, configuration }) {
  const { active, current, find, parse, open, close } = ports;
  let menu, stopped = false;

  async function pick(source, title, placeholder, items) {
    const reply = await request({ type: 'pick', title, placeholder, items,
      options: { matchDescription: true, matchDetail: true } }, source.token);
    if (source.token.isCancellationRequested || !reply.ok) return;
    return items ? Number.isInteger(reply.value) ? reply.value : undefined : reply.value;
  }

  async function forward(source) {
    const title = say('Forward a Port');
    // The view opens behind the question.
    void show();
    let found = [];
    try { found = await candidates(); }
    catch { log('Port suggestions unavailable. Enter a port manually.'); }
    let remoteAddress;
    if (found.length) {
      const choice = await pick(source, title, words.choose, [
        { handle: 0, label: 'Enter a port...' },
        ...found.map(({ label, description }, i) => ({ handle: i + 1, label, description })),
      ]);
      if (choice === undefined) return;
      remoteAddress = found[choice - 1]?.address;
    }
    if (!remoteAddress) {
      const value = await pick(source, title, words.enter);
      if (value === undefined) return;
      remoteAddress = parse(typeof value === 'string' ? value.trim() : '');
      if (!remoteAddress) return notify(words.wrong, 'warn');
    }
    if (!source.token.isCancellationRequested) await open({ remoteAddress }, source);
  }

  // The window shows an input in a row of the Ports view.
  async function edit(source, kind, item, value) {
    const reply = await request({ type: 'portInput', kind, key: item?.key, value }, source.token);
    if (!source.token.isCancellationRequested && reply.ok && typeof reply.value === 'string') return reply.value.trim();
  }

  async function forwardInline(source) {
    const remoteAddress = parse(await edit(source, 'new', undefined, ''));
    if (remoteAddress) await open({ remoteAddress }, source);
  }

  async function rename(source, item) {
    const before = item.label || String(item.remote.port);
    const value = await edit(source, 'label', item, before);
    if (value === undefined || value === before || !current(item)) return;
    return { port: item.remote.port, label: ports.rename(item, value) };
  }

  async function move(source, item) {
    const value = await edit(source, 'localPort', item, '');
    if (!value || !current(item)) return;
    const wanted = Number(value), port = await ports.move(item, wanted, source);
    if (wanted && port && port !== wanted) {
      notify(say`The local port ${value} is not available. Port number ${port} has been used instead`, 'warn');
    }
  }

  // The choice stays in the user settings, for this port in every window.
  async function setProtocol(item, protocol) {
    const setting = 'remote.portsAttributes', port = String(item.remote.port);
    const mine = configuration.userLocal.getValue(setting) ?? {};
    await saveSetting(setting, { ...mine, [port]: { ...mine[port], protocol } });
  }

  const link = item => item.link ?? item.dto.protocol + '://' + item.dto.localAddress;
  const browse = (item, guest) => visit(link(item), !guest);

  async function chooseToOpen(source, guest) {
    const list = active(), last = list.length;
    const chosen = await pick(source, say('Open Port in Browser'), say('Choose the port to open'), [
      ...list.map((item, handle) => ({ handle, label: item.dto.localAddress + ' → ' + item.key, description: item.label })),
      { handle: last, label: last ? say('Open the Ports view...')
        : say('No ports currently forwarded. Open the Ports view to get started.') },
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
    const title = verify ? 'Verify Browser Connection' : mode === 'stop' ? 'Stop Forwarding' : say('Copy Local Address');
    const choice = await pick(source, title, say('Choose a forwarded port'), list.map((item, handle) => ({
      handle, label: item.dto.localAddress + ' → ' + item.key, description: item.label, detail: item.detail,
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
    if (words.stopped) notify('Stopped forwarding ' + item.key + '.');
  }

  function command(action) {
    return async (arg, guest = false) => {
      if (stopped) return;
      cancel();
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
      let item = target && find(target);
      if (!target) {
        const reply = await request({ type: 'portInput', kind: 'selected' }, source.token);
        item = reply.ok ? active().find(item => item.key === reply.value) : undefined;
      }
      if (item?.dto && !source.token.isCancellationRequested) return action(source, item, guest);
    });
  }

  function cancel() {
    menu?.cancel();
    menu = undefined;
  }

  return {
    cancel, link, show,
    stop() {
      stopped = true;
      cancel();
    },
    all: new Map([
      ...browserNetwork ? [['codeGPUI.ports.verifyBrowserConnection', command(source => manage(source, 'verify'))]] : [],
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
      ...ports.closeUnused ? [['workbench.remote.action.closeUnusedPorts', command(() => ports.closeUnused())]] : [],
    ]),
  };
}
