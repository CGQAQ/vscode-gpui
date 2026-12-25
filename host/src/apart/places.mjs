import { MOST } from './role.mjs';

const list = value => Array.isArray(value) ? value : value === undefined ? [] : [value];
const idOf = extension => extension.identifier.value.toLowerCase();

/** Where an extension wants to run, best first. The rules are the ones of VS Code on a desktop. */
export function extensionKinds({ extensionKind, main, browser }) {
  const named = list(extensionKind).filter(kind => ['ui', 'workspace', 'web', '-web'].includes(kind));
  const kinds = named.filter(kind => kind !== '-web');
  if (kinds.length) return kinds;
  if (named.length) return ['ui', 'workspace'];
  return !main && browser ? ['web'] : ['workspace'];
}

/** Extensions that need each other stay together, as do extensions with the same number. */
function numbers(extensions, wanted, first, log) {
  const groups = new Map(extensions.map((extension, i) => [idOf(extension), i + 1]));
  const join = (from, to) => { for (const [id, group] of groups) if (group === from) groups.set(id, to); };
  const together = (extension, others) => {
    for (const other of list(others)) {
      const group = typeof other === 'string' && groups.get(other.toLowerCase());
      if (group) join(group, groups.get(idOf(extension)));
    }
  };
  for (const extension of extensions) {
    together(extension, extension.extensionDependencies);
    if (extension.enabledApiProposals?.includes('extensionAffinity')) together(extension, extension.extensionAffinity);
  }
  // Connections to other computers are made next to the workbench.
  const fixed = new Set(extensions.filter(({ activationEvents }) => activationEvents?.some?.(event => String(event).startsWith('onResolveRemoteAuthority')))
    .map(extension => groups.get(idOf(extension))));
  const chosen = new Map(), known = new Map();
  let last = 0;
  for (const [id, number] of Object.entries(wanted)) {
    const group = groups.get(id.toLowerCase());
    if (!group) continue;
    if (!Number.isInteger(number) || number <= 0) {
      log(`Ignoring the extension host of '${id}', because its number is not a positive integer.`);
      continue;
    }
    if (fixed.has(group)) log(`'${id}' stays in the first extension host, because it connects to other computers.`);
    else if (chosen.has(group)) known.set(number, chosen.get(group));
    else if (known.has(number)) chosen.set(group, known.get(number));
    else if (first + last + 1 > MOST) log(`Ignoring the extension host of '${id}', because there are too many already.`);
    else {
      known.set(number, ++last);
      chosen.set(group, last);
    }
  }
  return id => chosen.get(groups.get(id)) ?? 0;
}

/**
 * Shares out extensions to extension hosts. The first host is the usual one.
 * Without a host for web extensions, these have no place. Those that `far` has
 * by their ID run on another computer, in the last host. That one also looks
 * for files and starts tasks there, so with `runsThere` it's there without them.
 * `own` has extensions of the app for that host.
 */
export function placeExtensions(extensions, { webWorker = 'auto', affinity, far, runsThere = false, own = [] } = {}, log = () => {}) {
  const wanted = affinity && typeof affinity === 'object' ? affinity : {};
  const hosts = [{ web: false, affinity: 0, extensions: [] }];
  const left = [], runs = [], there = [...own];
  for (const extension of extensions) {
    if (far?.has(idOf(extension))) {
      there.push(extension);
      continue;
    }
    const place = extensionKinds(extension).map(kind => kind !== 'web' ? 'node' : webWorker !== false && 'web').find(Boolean);
    // Everything without code, such as a color theme, needs no host at all.
    if (!extension.main && !extension.browser) hosts[0].extensions.push(extension);
    else if (place) runs.push([extension, place === 'web']);
    else left.push(extension);
  }
  for (const web of [false, true]) {
    const mine = runs.filter(([, needs]) => needs === web).map(([extension]) => extension);
    if (web && !mine.length && webWorker !== true) continue;
    const base = web ? hosts.length : 0;
    if (web) hosts.push({ web, affinity: 0, extensions: [] });
    const number = numbers(mine, wanted, hosts.length - 1, log);
    for (const extension of mine) {
      const at = number(idOf(extension));
      while (hosts.length <= base + at) hosts.push({ web, affinity: hosts.length - base, extensions: [] });
      hosts[base + at].extensions.push(extension);
    }
  }
  if (runsThere || there.some(extension => extension.main || extension.browser)) hosts.push({ web: false, affinity: 0, there: true, extensions: there });
  else hosts[0].extensions.push(...there);
  return { hosts, left };
}
