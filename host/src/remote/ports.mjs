// The ports of the other computer that programs here can reach. VS Code's own
// classes keep them: its tunnels, its list with what it brings back, and its
// answers for extensions. This gives them what they need from the window.
import { randomUUID } from 'node:crypto';
import { raceTimeout } from 'vs/base/common/async.js';
import { Emitter, Event } from 'vs/base/common/event.js';
import { OperatingSystem } from 'vs/base/common/platform.js';
import { URI } from 'vs/base/common/uri.js';
import {
  extractLocalHostUriMetaDataForPortMapping, extractQueryLocalHostUriMetaDataForPortMapping,
} from 'vs/platform/tunnel/common/tunnel.js';
import { TunnelService } from 'vs/platform/tunnel/node/tunnelService.js';
import { MainThreadTunnelService } from 'vs/workbench/api/browser/mainThreadTunnelService.js';
import { PortsEnablement } from 'vs/workbench/services/remote/common/remoteExplorerService.js';
import {
  makeAddress, mapHasAddressLocalhostOrAllInterfaces as findAddress, parseAddress, TunnelCloseReason, TunnelModel, UserTunnelSource,
} from 'vs/workbench/services/remote/common/tunnelModel.js';
import { createTunnelCommands } from '../tunnel-commands.mjs';
import { endLease, startLease } from '../tunnel-handles.mjs';
import { say } from '../words.mjs';
import { options } from './connection.mjs';
import { createForwarder } from './forwarder.mjs';

const SETTINGS = ['remote.autoForwardPorts', 'remote.autoForwardPortsSource', 'remote.autoForwardPortsFallback', 'remote.forwardOnOpen',
  'remote.portsAttributes', 'remote.otherPortsAttributes', 'remote.localPortHost', 'remote.restoreForwardedPorts'];
const KEPT = 'workbench/remote.tunnels';
const PATIENCE = 20000;

/** The settings as VS Code's classes read them. An extension can change what counts without a choice of the user. */
function createSettings(configuration, save) {
  const changes = new Emitter(), usual = {};
  const layers = () => [configuration.userLocal, configuration.workspace];
  const isSet = key => layers().some(layer => layer.getValue(key) !== undefined);
  const getValue = key => !isSet(key) && key in usual ? usual[key] : configuration.defaults.merge(...layers()).getValue(key);
  const read = () => new Map(SETTINGS.map(key => [key, JSON.stringify(getValue(key))]));
  let before = read();
  function changed() {
    const now = read(), affected = new Set(SETTINGS.filter(key => before.get(key) !== now.get(key)));
    before = now;
    if (affected.size) changes.fire({ affectsConfiguration: key => affected.has(key) });
  }
  return {
    getValue, isSet, changed, onDidChangeConfiguration: changes.event,
    inspect: key => ({ userRemoteValue: configuration.userLocal.getValue(key) }),
    updateValue: (key, value) => save(key, value),
    use(key, value) {
      usual[key] = value;
      changed();
    },
  };
}

/** The line that has started the program, and its number. */
function programOf({ runningProcess, hasRunningProcess, pid }) {
  if (!runningProcess) return hasRunningProcess ? say('Process information unavailable') : '';
  const line = runningProcess.replace(/\0/g, ' ').trim();
  return pid ? `${line} (${pid})` : line;
}

/** What VS Code keeps in its storage, in one entry of ours. */
function createStore(storage, log) {
  function read() {
    try { return JSON.parse(storage.$initializeExtensionStorage(true, KEPT) ?? '{}'); }
    catch (error) {
      log(error.message);
      return {};
    }
  }
  function change(act) {
    const all = read();
    act(all);
    try { storage.$setValue(true, KEPT, all); } catch (error) { log(error.message); }
  }
  return {
    get: key => read()[key], getNumber: key => read()[key], keys: () => Object.keys(read()),
    store: (key, value) => change(all => { all[key] = value; }),
    remove: key => change(all => { delete all[key]; }),
    onDidChangeValue: () => Event.None,
  };
}

/** `place` says where the server listens. */
export function createPortsThere({ authority, workspace, place, ext, extensions, configuration, storage, logger, activate, ui, request, send, log, newSource, saveSetting, visit, preview, execute }) {
  const settings = createSettings(configuration, saveSetting);
  const names = new Map(extensions.map(({ identifier, displayName }) => [identifier.value, displayName || identifier.value]));
  const known = Promise.withResolvers();
  let commit, rows, joined = false, stopped = false;
  const { addressProvider, remoteSocketFactoryService, signService } = options(place, undefined, logger);
  const tunnels = new TunnelService(remoteSocketFactoryService, logger, signService, { get commit() { return commit; } }, settings);
  const dialogs = { info: text => ui.modalMessage('info', text) };
  const store = createStore(storage, log);
  const model = new TunnelModel(tunnels, store, settings, { remoteAuthority: authority },
    { resolveAuthority: async () => ({ authority: await addressProvider.getAddress() }) },
    { getWorkspace: () => ({ uri: workspace.configuration ?? workspace.folders[0]?.uri }) }, logger, dialogs,
    { activateByEvent: activate, extensions: [], onDidRegisterExtensions: Event.None }, { createKey() {} });
  const explorer = {
    tunnelModel: model, namedProcesses: new Map(), portsFeaturesEnabled: PortsEnablement.AdditionalFeatures, onEnabledPortsFeatures: Event.None,
    forward: (properties, attributes) => model.forward(properties, attributes),
    close: ({ host, port }, reason) => model.close(host, port, reason),
    setCandidateFilter: filter => model.setCandidateFilter(filter),
    onFoundNewCandidates: candidates => model.setCandidates(candidates),
  };
  const notify = (text, level = 'info') => { if (!stopped) send({ type: 'message', level, text }); };

  const itemOf = ([key, tunnel]) => ({
    key, tunnel, remote: { host: tunnel.remoteHost, port: tunnel.remotePort }, label: tunnel.name,
    dto: { localAddress: tunnel.localAddress, protocol: tunnel.protocol }, link: tunnel.localUri.toString(), detail: tunnel.source.description,
  });
  const active = () => [...model.forwarded, ...model.detected].map(itemOf).sort((a, b) => a.remote.port - b.remote.port || (a.key < b.key ? -1 : 1));
  const find = ({ host, port }) => active().find(({ tunnel }) =>
    tunnel === (findAddress(model.forwarded, host, port) ?? findAddress(model.detected, host, port)));
  const publish = () => {
    if (stopped) return;
    send({ type: 'ports', ports: active().map(item => ({
      key: item.key, port: item.remote.port, label: item.label ?? '', address: item.dto.localAddress, protocol: item.dto.protocol,
      origin: item.detail, process: programOf(item.tunnel), fixed: item.tunnel.closeable === false, menus: rows?.numbers(item),
    })) });
    rows?.flush();
  };
  for (const event of [model.onForwardPort, model.onClosePort, model.onPortName, model.onCandidatesChanged]) event(publish);

  async function forward({ remoteAddress, local, name, source = UserTunnelSource }) {
    const { host, port } = remoteAddress;
    const tunnel = await model.forward({ remote: { host, port }, local, name, elevateIfNeeded: true, source });
    if (tunnel && typeof tunnel !== 'string') return tunnel;
    notify(tunnel || say`Unable to forward ${host}:${port}. The host may not be available or that remote port may already be forwarded`, 'warn');
  }

  const commands = createTunnelCommands({
    ui, request, notify, log, newSource, visit, preview, saveSetting, configuration, candidates: async () => [],
    ports: {
      active, find, open: forward,
      current: ({ key }) => model.forwarded.has(key) || model.detected.has(key),
      parse(text) {
        const address = parseAddress(text ?? '');
        return address && address.port > 0 && address.port < 65536 ? address : undefined;
      },
      close: ({ remote }) => model.close(remote.host, remote.port, TunnelCloseReason.User),
      async closeUnused() {
        if (!await forwarder.closeUnused()) notify('The other computer does not say which of its ports are in use.');
      },
      rename({ remote }, name) {
        model.name(remote.host, remote.port, name);
        return name;
      },
      async move({ remote, tunnel }, local) {
        await model.close(remote.host, remote.port, TunnelCloseReason.Other);
        const moved = await forward({ remoteAddress: remote, local, name: tunnel.name, source: tunnel.source });
        return moved?.tunnelLocalPort;
      },
    },
    words: { enter: say('Port number or address (eg. 3000 or 10.10.10.10:2000).'), wrong: say('Forwarded port should be a number or a host:port.') },
  });

  // Extensions on this computer get a handle that ends with the port.
  const leases = new Map();
  const nameOf = ({ host, port }) => makeAddress(host, port);
  function lease(address) {
    const key = nameOf(address);
    if (!leases.has(key)) {
      const lease = randomUUID();
      leases.set(key, lease);
      startLease(lease);
    }
    return leases.get(key);
  }
  tunnels.onTunnelClosed(address => {
    const key = nameOf(address), lease = leases.get(key);
    leases.delete(key);
    if (lease) endLease(lease);
  });
  const quiet = promise => promise?.catch(error => log(`The ports of the other computer: ${error.message}`));
  const proxy = {
    $onDidTunnelsChange: () => quiet(ext.ExtHostTunnelService.$onDidTunnelsChange()),
    $registerCandidateFinder: on => quiet(ext.ExtHostTunnelService.$registerCandidateFinder(on)),
    $providePortAttributes: (...args) => ext.ExtHostTunnelService.$providePortAttributes(...args),
    $applyCandidateFilter: candidates => ext.ExtHostTunnelService.$applyCandidateFilter(candidates),
    $closeTunnel: (address, silent) => ext.ExtHostTunnelService.$closeTunnel(address, silent),
    $forwardPort: (options, creation) => ext.ExtHostTunnelService.$forwardPort(options, { ...creation, lease: lease(options.remoteAddress) }),
  };
  const api = new MainThreadTunnelService({ getProxy: () => proxy }, explorer, tunnels, { prompt: (_, text) => notify(text) }, settings, logger,
    { getEnvironment: () => known.promise }, { createKey() {} });
  const bound = Object.fromEntries(['$closeTunnel', '$getTunnels', '$hasTunnelProvider', '$onFoundNewCandidates', '$openTunnel', '$registerPortsAttributesProvider',
    '$setCandidateFilter', '$setRemoteTunnelService', '$unregisterPortsAttributesProvider'].map(name => [name, api[name].bind(api)]));
  const SOURCES = { 0: ['remote.autoForwardPorts', false], 2: ['remote.autoForwardPortsSource', 'output'], 3: ['remote.autoForwardPortsSource', 'hybrid'] };
  const service = {
    ...bound,
    // Only the other computer looks for programs with ports.
    $setRemoteTunnelService() {}, $onFoundNewCandidates() {},
    async $openTunnel(wanted, owner) {
      const dto = await bound.$openTunnel(wanted, names.get(owner) ?? owner);
      return dto && { ...dto, lease: lease(dto.remoteAddress) };
    },
    $closeTunnel(address) { if (!address.lease || leases.get(nameOf(address)) === address.lease) return bound.$closeTunnel(address); },
    // Without a way of its own, the extension would only do the same as this window.
    $setTunnelProvider(features, own) {
      if (own) return api.$setTunnelProvider(features, own);
      tunnels.setTunnelProvider(undefined);
    },
    $setCandidatePortSource(source) { if (SOURCES[source]) settings.use(...SOURCES[source]); },
    /** What extensions on the other computer call. */
    there: bound,
  };

  const forwarder = createForwarder({ explorer, model, tunnels, settings, store, commands, find, request, newSource, saveSetting, log, visit, preview,
    showSetting: key => execute('workbench.action.openSettings', [key]) });

  /** The address of a link here, if it leads to a port of the other computer. */
  async function resolve(uri) {
    const open = async ({ address, port }) => {
      const known = await tunnels.getExistingTunnel(address, port);
      const tunnel = known && typeof known !== 'string' ? known : await tunnels.openTunnel(addressProvider, address, port);
      return tunnel && typeof tunnel !== 'string' ? tunnel : undefined;
    };
    const wanted = extractLocalHostUriMetaDataForPortMapping(uri), asked = extractQueryLocalHostUriMetaDataForPortMapping(uri);
    if (!wanted && !asked) return uri;
    if (!await raceTimeout(known.promise.then(() => true), PATIENCE)) throw new Error('The other computer does not answer, so nobody can reach its ports.');
    if (asked) {
      const tunnel = await open(asked);
      // Some services compare the number in the address with that of the page.
      if (tunnel && tunnel.tunnelRemotePort !== asked.port) tunnel.dispose();
    }
    const tunnel = wanted && await open(wanted);
    if (!tunnel) return uri;
    const local = URI.parse(tunnel.localAddress).with({ path: uri.path });
    return local.scheme.startsWith(uri.scheme) ? local : uri.with({ authority: tunnel.localAddress });
  }

  return {
    service, commands: commands.all, resolve,
    settingsChanged: settings.changed,
    /** What extensions add to the rows of the view. */
    useRows(make) {
      rows = make(key => active().find(item => item.key === key));
      publish();
    },
    /** The server has said who it is. `found` are the ports that a resolver has forwarded itself. */
    async joined(server, found) {
      commit = server.commit;
      if (joined) return;
      joined = true;
      if (found?.features) tunnels.setTunnelFeatures(found.features);
      model.addEnvironmentTunnels(found?.environmentTunnels);
      forwarder.start(server.environment.os === OperatingSystem.Linux);
      known.resolve();
      await model.restoreForwarded();
    },
    /** A program in a terminal has printed an address with a port. */
    printed: address => forwarder.printed(address),
    async reset() { commands.cancel(); },
    async shutdown() {
      stopped = true;
      commands.stop();
      forwarder.stop();
      await tunnels.dispose();
    },
  };
}
