// Ports that nobody has asked for: a program over there begins to listen, or
// prints an address. The rules are those of `remoteExplorer.ts` in VS Code.
import { setTimeout as sleep } from 'node:timers/promises';
import { isAllInterfaces, isLocalhost } from 'vs/platform/tunnel/common/tunnel.js';
import {
  AutoTunnelSource, makeAddress, mapHasAddressLocalhostOrAllInterfaces as findAddress, OnPortForward, TunnelCloseReason, TunnelSource,
} from 'vs/workbench/services/remote/common/tunnelModel.js';
import { say } from '../words.mjs';

const ON = 'remote.autoForwardPorts', SOURCE = 'remote.autoForwardPortsSource', FALLBACK = 'remote.autoForwardPortsFallback';
const NEVER = 'remote.tunnelsView.autoForwardNeverShow';
const PAUSE = 5000, BETTER = 3000, MANY = 20;
// Node.js listens here for a debugger.
const INSPECT = 9229;

/** The other computer can be this one. Then a tunnel is a program with a port, too. */
const isOurs = ({ host, port }, tunnels) => (isLocalhost(host) || isAllInterfaces(host))
  && [...tunnels].some(({ localPort, remotePort }) => localPort === port && remotePort !== port);

/** Tells about new ports, but only about the best one of several. */
function createNotifier({ model, find, tell, browse, preview }) {
  let waiting = [], better, last = -Infinity, shown;
  const opened = new Set();

  async function choose() {
    waiting.sort((a, b) => a.tunnelRemotePort - b.tunnelRemotePort);
    const first = waiting.shift();
    if (!first) return;
    const port = first.tunnelRemotePort;
    if (port % 1000 === 0 || (port < 10000 && port !== INSPECT)) return better = first;
    better = undefined;
    waiting.push(first);
    await sleep(BETTER, undefined, { ref: false });
    return better || !waiting.includes(first) ? undefined : first;
  }

  return {
    async act(list) {
      waiting = [...list];
      const tunnel = await choose();
      if (!tunnel) return;
      const remote = { host: tunnel.tunnelRemoteHost, port: tunnel.tunnelRemotePort };
      const { onAutoForward: action } = (await model.getAttributes([remote]))?.get(remote.port) ?? {};
      const { label } = (await model.getAttributes([remote], false))?.get(remote.port) ?? {};
      const item = find(remote);
      if (!item || action === OnPortForward.Silent) return;
      if (action === OnPortForward.OpenPreview) return preview(item);
      if (action === OnPortForward.OpenBrowser) return browse(item);
      if (action === OnPortForward.OpenBrowserOnce) {
        if (!opened.has(tunnel.localAddress)) browse(item);
        return void opened.add(tunnel.localAddress);
      }
      if (performance.now() - last <= PAUSE) return;
      last = performance.now();
      shown?.close();
      const own = shown = tell(item, label);
      own.port = remote.port;
      own.closed.then(() => { if (shown === own) shown = undefined; });
    },
    hide(ports) {
      waiting = waiting.filter(({ tunnelRemotePort }) => !ports.includes(tunnelRemotePort));
      if (ports.includes(shown?.port)) shown.close();
    },
  };
}

export function createForwarder({ explorer, model, tunnels, settings, store, commands, find, request, newSource, saveSetting, showSetting, log, visit, preview }) {
  const quiet = promise => void promise.catch(error => log(`The ports of the other computer: ${error.message}`));
  const isAuto = ({ source }) => source.source === TunnelSource.Auto;
  // What was forwarded because of a program, and what others had forwarded before.
  const own = new Set(), seen = new Set();
  let linux = false, before, stopped = false;
  const reads = source => linux && settings.getValue(ON) && settings.getValue(SOURCE) === source;

  function tell(item, label) {
    const source = newSource(), name = label ? ` (${label})` : '';
    const text = `Your application${name} running on port ${item.remote.port} is available.  [See all forwarded ports](command:~remote.forwardedPorts.focus)`;
    const closed = (async () => {
      if (store.get(NEVER)) return;
      const items = [say('Open in Browser'), say('Preview in Editor'), say("Don't Show Again")].map((label, handle) => ({ handle, label }));
      const { ok, value } = await request({ type: 'pick', title: text, items, notice: { level: 'info', shared: true } }, source.token);
      const now = ok ? find(item.remote) : undefined;
      if (value === 0 && now) visit(commands.link(now), true);
      if (value === 1 && now) preview(commands.link(now));
      if (value === 2 && ok) store.store(NEVER, true);
    })();
    quiet(closed);
    return { closed: closed.catch(() => {}), close: () => source.cancel() };
  }
  const notifier = createNotifier({ model, find, tell, browse: item => visit(commands.link(item), true), preview: item => preview(commands.link(item)) });

  async function forward(address, attributes) {
    const tunnel = await explorer.forward({ remote: { host: address.host, port: address.port }, source: AutoTunnelSource }, attributes ?? null);
    return typeof tunnel === 'object' ? tunnel : undefined;
  }

  /** Programs that listen on a port, as the other computer has found them. */
  async function look() {
    const found = [], all = model.candidates;
    const attributes = await model.getAttributes(all);
    for (const value of all) {
      const key = makeAddress(value.host, value.port), wish = attributes?.get(value.port);
      // Without the name of its program nobody knows whose port it is.
      if (!value.detail || isOurs(value, model.forwarded.values())) continue;
      if (before.has(key) && wish?.onAutoForward === undefined) continue;
      if (own.has(key) || seen.has(key) || findAddress(model.detected, value.host, value.port)) continue;
      if (wish?.onAutoForward === OnPortForward.Ignore) continue;
      const known = findAddress(model.forwarded, value.host, value.port), tunnel = await forward(value, wish);
      if (!tunnel) continue;
      (known ? seen : own).add(key);
      found.push(tunnel);
    }
    return found;
  }

  const start = () => { before = new Set(model.candidates.map(({ host, port }) => makeAddress(host, port))); };

  async function changed(gone) {
    // What was there before the window came is not new.
    if (!before) return start();
    if (!reads('process') && !reads('hybrid')) return;
    const closed = [];
    for (const [key, { host, port }] of gone) {
      const tunnel = findAddress(model.forwarded, host, port);
      if (own.delete(key) || (tunnel && isAuto(tunnel) && reads('hybrid'))) {
        if (tunnel) await explorer.close({ host: tunnel.remoteHost, port: tunnel.remotePort }, TunnelCloseReason.AutoForwardEnd);
        closed.push(port);
      } else if (seen.delete(key)) closed.push(port);
      else before.delete(key);
    }
    if (closed.length) notifier.hide(closed);
    // This can take a while, and a better port can come meanwhile.
    if (reads('process')) quiet(notifier.act(await look()));
  }
  // One after the other, or a port would be forwarded twice.
  let turn = Promise.resolve();
  const listeners = [
    settings.onDidChangeConfiguration(event => { if (before && event.affectsConfiguration(ON) && settings.getValue(ON)) start(); }),
    model.onCandidatesChanged(gone => { turn = turn.then(() => stopped ? undefined : changed(gone)).catch(error => log(error.message)); }),
    tunnels.onTunnelClosed(({ port }) => notifier.hide([port])),
    model.onForwardPort(tunnel => { if (tunnel && isAuto(tunnel)) quiet(limit()); }),
  ];

  /** So many ports are not what anybody wants to see. */
  async function limit() {
    const most = settings.getValue(FALLBACK) ?? MANY;
    // Whoever has chosen the source wants to keep it.
    if (!most || (most === MANY && settings.isSet(SOURCE)) || !reads('process') || [...model.forwarded.values()].filter(isAuto).length <= most) return;
    await saveSetting(SOURCE, 'hybrid');
    const text = say('Over 20 ports have been automatically forwarded. The `process` based automatic port forwarding has been switched to `hybrid` in settings. Some ports may no longer be detected.');
    const items = [say('Undo'), say('Show Setting')].map((label, handle) => ({ handle, label }));
    const { ok, value } = await request({ type: 'pick', title: text, items, notice: { level: 'warn' } });
    if (ok && value === 0) await saveSetting(SOURCE, 'process');
    if (ok && value === 1) await showSetting(SOURCE);
  }

  return {
    /** Only on Linux the server finds the programs with ports. */
    start(isLinux) {
      linux = isLinux;
      if (!linux) settings.use(SOURCE, 'output');
    },
    /** Closes the ports whose programs have ended. False says that nobody knows the programs. */
    async closeUnused() {
      if (!linux || settings.getValue(SOURCE) === 'output') return false;
      const unused = [...model.forwarded.values()].filter(tunnel => tunnel.hasRunningProcess === false);
      for (const { remoteHost: host, remotePort: port } of unused) await explorer.close({ host, port }, TunnelCloseReason.User);
      return true;
    },
    async printed({ host, port }) {
      if (stopped || !settings.getValue(ON) || findAddress(model.detected, host, port)) return;
      const wish = (await model.getAttributes([{ host, port }]))?.get(port);
      if (wish?.onAutoForward === OnPortForward.Ignore) return;
      // The list of programs has all others, but not those of the administrator.
      if (reads('process') && !tunnels.isPortPrivileged(port)) return;
      const tunnel = await forward({ host, port }, wish);
      if (tunnel) await notifier.act([tunnel]);
    },
    stop() {
      stopped = true;
      for (const listener of listeners) listener.dispose();
    },
  };
}
