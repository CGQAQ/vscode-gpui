import { fork } from 'node:child_process';
import { CancellationError, isCancellationError } from 'vs/base/common/errors.js';
import { Emitter } from 'vs/base/common/event.js';
import { URI } from 'vs/base/common/uri.js';
import { ExtHostContext, MainContext } from 'vs/workbench/api/common/extHost.protocol.js';
import { RPCProtocol } from 'vs/workbench/services/extensions/common/rpcProtocol.js';
import { hostEnvironment } from '../code-cache.mjs';
import { inspected } from '../development.mjs';
import { startThere } from '../remote/host.mjs';
import { saveChain } from '../save.mjs';
import { createChannel } from './channel.mjs';
import { createPatience } from './patience.mjs';
import { createFilter, createOwners, register, route, TESTED } from './routes.mjs';

// How long a host may take to end.
const EXIT = 6000;

/** The names that VS Code gives its hosts. */
export function hostName({ web, affinity, there }) {
  if (there) return 'Extension Host (Remote)';
  return 'Extension Host' + (web ? ' (Worker)' : '') + (affinity ? ' ' + (affinity + 1) : '');
}

/** What the Process Explorer calls it. */
const processName = ({ web, affinity }) => 'extension-host' + (web ? '-web' : '') + (affinity ? '-' + (affinity + 1) : '');

/** One more extension host in a process of its own. Nothing is sent before it knows what to run. */
function startHost(number, place, { log, answer, ended }) {
  const child = fork(process.argv[1], ['--apart', String(number), processName(place)], {
    serialization: 'advanced', stdio: ['ignore', 'pipe', 'pipe', 'ipc'], windowsHide: true, env: hostEnvironment(),
    // The first host has the port of the debugger. Only the extensions that somebody works on have another one.
    execArgv: [...process.execArgv.filter(option => !option.startsWith('--inspect')),
      ...inspected && place.extensions.some(({ isUnderDevelopment }) => isUnderDevelopment) ? ['--inspect-brk=127.0.0.1:0'] : []],
  });
  const name = hostName(place), received = new Emitter(), gone = Promise.withResolvers();
  let stopping = false, alive = true;
  const channel = createChannel(child, saveChain);
  channel.hold(true);
  const rpc = new RPCProtocol({ onMessage: received.event, send: packet => channel.packet(packet) }, null, null);
  const patience = createPatience(rpc, { name, log });
  // Only the messages of the channel are for the workbench. This is text of programs and crashes.
  for (const stream of [child.stdout, child.stderr]) stream.on('data', data => log(data.toString().trimEnd()));
  child.on('message', items => {
    patience.heard();
    channel.receive(items, received, message => answer(message, channel.post));
  });
  child.on('error', error => log(name + ': ' + error.message));
  const end = code => {
    if (!alive) return;
    alive = false;
    rpc.dispose();
    patience.end();
    gone.resolve();
    if (!stopping) ended(code);
  };
  // What it has said last may still be on its way. A program of an extension can keep the pipes open.
  child.on('close', end);
  child.on('exit', code => setTimeout(end, 1000, code).unref());
  return {
    name, place, rpc, tell: channel.post, pid: child.pid, gone: gone.promise,
    alive: () => alive,
    begun: patience.begun,
    wait: patience.wait,
    begin(init) {
      child.send(init);
      channel.hold(false);
    },
    stop(reason) {
      stopping = true;
      channel.post({ type: 'terminate', reason });
      setTimeout(() => child.kill(), EXIT).unref();
    },
  };
}

/**
 * All extension hosts. `ext` calls extensions, wherever they run, and `set`
 * gives them a service of the workbench. With a single host both go straight to it.
 * `far` has what the host on another computer needs, and `far.limit` the services for it.
 * `events` has what activates each extension.
 * What `far.takes` accepts never reaches them.
 */
export function createHosts({ rpc, places, events, log, answer = () => {}, ended = () => {}, far }) {
  const names = Object.keys(ExtHostContext);
  // All hosts know all extensions, and each runs its own.
  let version = 1;
  const delta = (list, isMine) => ({ versionId: version, toAdd: list, toRemove: [], myToRemove: [], myToAdd: isMine ? list.map(({ identifier }) => identifier) : [],
    addActivationEvents: Object.fromEntries(list.map(({ identifier }) => [identifier.value.toLowerCase(), events[identifier.value.toLowerCase()]])) });
  if (places.length === 1) {
    return {
      async add(list) {
        version++;
        await rpc.getProxy(ExtHostContext.ExtHostExtensionService).$deltaExtensions(delta(list, true));
      },
      ext: Object.fromEntries(names.map(name => [name, rpc.getProxy(ExtHostContext[name])])),
      set: (name, service) => rpc.set(MainContext[name], service),
      start() {}, connect() {}, leaveThere() {}, there: () => undefined, tell() {}, stop: async () => {}, place: () => undefined,
    };
  }
  const owners = createOwners(), filter = createFilter(places.findIndex(({ there }) => there));
  const others = places.slice(1).map((place, i) => {
    const name = hostName(place), left = why => {
      const adapters = owners.of('debugAdapter', i + 1);
      owners.leave(i + 1);
      filter.leave(i + 1);
      ended({ name, extensions: place.extensions, adapters, ...why });
    };
    return place.there ? startThere(i + 1, place, { ...far, name, log, ended: reason => left({ reason }) })
      : startHost(i + 1, place, { log, answer: (message, reply) => answer(message, reply), ended: code => left({ code }) });
  });
  const hosts = [{ rpc, alive: () => true, wait: call => call }, ...others];
  for (const [host, { extensions }] of places.entries()) {
    for (const extension of extensions) owners.set('extension', extension.identifier.value.toLowerCase(), host);
    if (extensions.some(({ isUnderDevelopment }) => isUnderDevelopment)) owners.set('extension', TESTED, host);
  }

  // As in VS Code, a host whose extensions don't wait for an event hears nothing of it.
  // So a command here also runs while another computer is out of reach.
  const wanted = places.map(({ extensions }) => new Set(extensions.flatMap(({ identifier }) => events[identifier.value.toLowerCase()] ?? [])));
  const wants = (host, method, [event]) => method !== '$activateByEvent' || wanted[host].has(event);

  const call = (host, name, method, args) => hosts[host]?.alive()
    ? hosts[host].rpc.getProxy(ExtHostContext[name])[method](...args) : Promise.reject(new CancellationError());
  // A host that has a problem with some news does not spoil them for the others.
  const quiet = promise => promise.catch(error => { if (!isCancellationError(error)) log(error?.stack || error); });

  async function split(name, method, args, parts) {
    const answers = [];
    await Promise.all([...new Set(parts)].map(async host => {
      const mine = parts.flatMap((part, i) => part === host ? [i] : []);
      const found = await call(host, name, method, [mine.map(i => args[0][i]), ...args.slice(1)]);
      mine.forEach((i, at) => { answers[i] = found?.[at]; });
    }));
    return answers;
  }

  async function askInTurn(one) {
    const answers = [];
    for (let i = 0; i < hosts.length; i++) answers.push(await (i ? quiet(hosts[i].wait(one(i))) : one(i)));
    return answers;
  }

  // A command may belong to an extension that is still about to start.
  let ready;
  const started = () => ready ??= Promise.all(others.filter(({ place }) => place.extensions.length).map(host =>
    quiet(host.wait(host.rpc.getProxy(ExtHostContext.ExtHostExtensionService).$activateByEvent('*', 0)))));

  function send(name, method, args) {
    if (method === '$executeContributedCommand' && !owners.has('command', args[0])) return started().then(() => dispatch(name, method, args));
    return dispatch(name, method, args);
  }

  function dispatch(name, method, args) {
    const { host, every, inTurn, strict, running, join, split: parts, groups } = route(owners, name, method, args);
    if (parts) return split(name, method, args, parts);
    if (groups) return Promise.all([...groups].map(([host, list]) => call(host, name, method, [list, ...args.slice(1)]))).then(join);
    if (!every) return call(host, name, method, args);
    const one = i => i && !(hosts[i].alive() && wants(i, method, args)) ? Promise.resolve() : call(i, name, method, args);
    if (inTurn) return askInTurn(one).then(join);
    const [first, ...rest] = hosts.map((_, i) => one(i));
    const waiting = rest.map((promise, i) => {
      const answer = (strict ? p => p : quiet)(others[i].wait(promise));
      return running && !others[i].begun() ? undefined : answer;
    });
    return join ? Promise.all([first, ...waiting]).then(join) : first;
  }

  const ext = Object.fromEntries(names.map(name => {
    const methods = new Map();
    return [name, new Proxy({}, {
      get(_, method) {
        if (typeof method !== 'string' || method[0] !== '$') return undefined;
        if (!methods.has(method)) methods.set(method, (...args) => send(name, method, args));
        return methods.get(method);
      },
    })];
  }));

  /** The same service for each host. What it registers belongs to the host. */
  function serve(host, name, service) {
    if (places[host].there) service = far.limit(name, service);
    const known = new Map();
    return new Proxy({}, {
      get(_, method) {
        if (typeof service[method] !== 'function' || typeof method !== 'string') return service[method];
        if (!known.has(method)) known.set(method, (...args) => {
          if (places[host].there && far.takes(name, method, args)) return undefined;
          if (!filter.allows(host, name, method)) return undefined;
          if (method === '$registerDebugTypes') return service[method](filter.debugTypes(host, args[0]), register(owners, host, name, method, args));
          const undo = register(owners, host, name, method, args);
          if (!undo) return service[method](...args);
          try {
            const result = service[method](...args);
            result?.catch?.(undo);
            return result;
          } catch (error) {
            undo();
            throw error;
          }
        });
        return known.get(method);
      },
    });
  }

  return {
    ext,
    /** Extensions that came later run in the first host. */
    async add(list) {
      version++;
      places[0].extensions.push(...list);
      for (const { identifier } of list) {
        const id = identifier.value.toLowerCase();
        owners.set('extension', id, 0);
        for (const event of events[id]) wanted[0].add(event);
      }
      const [mine, ...rest] = hosts.map((host, i) => host.alive() ? host.rpc.getProxy(ExtHostContext.ExtHostExtensionService).$deltaExtensions(delta(list, !i)) : undefined);
      for (const promise of rest) if (promise) void quiet(promise);
      await mine;
    },
    set(name, service) { hosts.forEach((host, i) => host.rpc.set(MainContext[name], serve(i, name, service))); },
    /** The others start with the same data, but with extensions of their own. */
    start(init, more) {
      others.forEach((host, i) => host.begin({
        ...more, place: places[i + 1],
        init: JSON.stringify({
          ...init, parentPid: process.pid,
          environment: { ...init.environment, skipWorkspaceStorageLock: true },
          logsLocation: host.place.web ? URI.joinPath(init.logsLocation, 'webWorker') : init.logsLocation,
          extensions: { ...init.extensions, myExtensions: places[i + 1].extensions.map(extension => extension.identifier) },
        }),
      }));
    },
    /** The server of the other computer has said who it is. */
    connect(server) { for (const host of others) host.connect?.(server); },
    /** It can't run anything for us. Nobody waits for it from now on. */
    leaveThere() { for (const host of others) if (host.place.there) host.stop(); },
    /** Calls to the host on the other computer alone. */
    there: name => others.find(host => host.place.there && host.alive())?.rpc.getProxy(ExtHostContext[name]),
    tell(message) { for (const host of others) host.tell(message); },
    /** Extensions may still save something, so the workbench waits for the others. */
    async stop(reason) {
      for (const host of others) host.stop(reason);
      await Promise.all(others.map(host => host.gone));
    },
    place(id) {
      const host = owners.get('extension', id.toLowerCase());
      return host ? { host: hostName(places[host]), web: places[host].web, pid: others[host - 1].pid } : undefined;
    },
  };
}
