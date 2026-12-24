import { address, endpoint } from './loopback.mjs';

const actions = [undefined, 'notify', 'openBrowser', 'openPreview', 'silent', 'ignore', 'openBrowserOnce'];
const range = (value, port) => value === undefined || value === port
  || (Array.isArray(value) && value.length === 2 && value.every(Number.isInteger) && value[0] <= port && port < value[1]);

// Local windows have no remote process finder. Retain only explicitly
// reported loopback candidates. No process arguments are collected or shown.
export function createPortAttributes({ api, configuration, newSource, log }) {
  let pid, source = 1, filter = false;
  const selectors = new Map(), lookups = new Set();
  const candidates = new Map();
  const reset = () => {
    candidates.clear();
    for (const lookup of lookups) lookup.source.cancel();
  };
  const service = {
    $setRemoteTunnelService(processId) {
      reset();
      pid = Number.isSafeInteger(processId) && processId > 0 ? processId : undefined;
    },
    $setCandidatePortSource(value) {
      reset();
      source = [0, 1, 2, 3].includes(value) ? value : 0;
    },
    $setCandidateFilter() { filter = true; },
    $onFoundNewCandidates(ports) {
      candidates.clear();
      // This message carries process candidates, not terminal output.
      if (!pid || (source !== 1 && source !== 3) || !Array.isArray(ports)) return;
      for (const entry of ports.slice(0, 256)) {
        const target = endpoint(entry?.host, entry?.port);
        if (!target || entry.pid === pid) continue;
        candidates.set(address(target), target);
      }
    },
    $registerPortsAttributesProvider(selector, handle) {
      if (Number.isSafeInteger(handle) && selector) selectors.set(handle, selector);
    },
    $unregisterPortsAttributesProvider(handle) {
      selectors.delete(handle);
      for (const lookup of lookups) if (lookup.handles.includes(handle)) lookup.source.cancel();
    },
  };

  async function suggestions() {
    const all = [...candidates.values()];
    if (!all.length) return [];
    const accepted = filter ? await api.$applyCandidateFilter(all) : all;
    const selected = all.filter(target => accepted.some(entry => entry.host === target.host && entry.port === target.port)).slice(0, 32);
    // Ignore affects suggestions, never an explicitly typed destination.
    const details = await Promise.all(selected.map(describe));
    return selected.filter((target, i) => candidates.get(address(target)) === target && details[i].action !== 'ignore');
  }

  function setting(target) {
    if (!configuration) return {};
    const { defaults, userLocal, workspace } = configuration;
    const settings = defaults.merge(userLocal, workspace);
    const entries = settings.getValue('remote.portsAttributes') ?? {};
    const exact = entries[address(target)] ?? entries[target.port];
    if (exact) return exact;
    for (const [key, value] of Object.entries(entries)) {
      const parts = /^(\d+)-(\d+)$/.exec(key);
      if (parts && Number(parts[1]) <= target.port && target.port <= Number(parts[2])) return value;
    }
    return settings.getValue('remote.otherPortsAttributes') ?? {};
  }

  async function describe(target) {
    const { port } = target;
    const configured = setting(target) ?? {};
    // These are manual requests with no process command line. Do not
    // broaden a commandPattern selector to every process on this machine.
    const handles = [...selectors].filter(([, selector]) => !selector.commandPattern
      && range(selector.portRange, port)).map(([handle]) => handle);
    let action = configured.onAutoForward;
    if (handles.length && !actions.includes(action ?? '')) {
      const source = newSource();
      const lookup = { handles, source };
      lookups.add(lookup);
      const deadline = setTimeout(() => source.cancel(), 2000);
      try {
        const results = await Promise.race([
          api.$providePortAttributes(handles, [port], undefined, undefined, source.token),
          new Promise(resolve => source.token.onCancellationRequested(() => resolve([]))),
        ]);
        if (!source.token.isCancellationRequested) {
          const item = results.find(item => item.port === port && Number.isInteger(item.autoForwardAction));
          action = actions[item?.autoForwardAction];
        }
      } catch {
        log('Port attributes unavailable. Manual approval is still required.');
      } finally {
        clearTimeout(deadline);
        lookups.delete(lookup);
        source.dispose();
      }
    }
    return { label: configured.label, protocol: configured.protocol,
      action: actions.includes(action) ? action : undefined };
  }

  return { service, setting, describe, suggestions, reset };
}
