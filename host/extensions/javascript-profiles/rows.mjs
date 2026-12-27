// The rows of the tables of a profile. Each knows how to make those below it.

/** The end of a path, from the folder of the program on. */
export function shortPlace(place, root) {
  if (!place) return '';
  let text = place.path ?? place.url;
  if (text.startsWith('file:')) {
    try { text = decodeURIComponent(new URL(text).pathname).replace(/^\/([a-z]:)/i, '$1'); } catch { /* It stays as it is. */ }
  }
  const plain = path => path.replaceAll('\\', '/'), base = root && plain(root).replace(/\/$/, '') + '/';
  if (base && plain(text).toLowerCase().startsWith(base.toLowerCase())) text = plain(text).slice(base.length);
  return `${text}:${place.line + 1}`;
}

/** Whose code it is: the program's, a package's, that of Node.js or the browser, or one without a script. */
export function ownerOf({ place }) {
  if (!place) return 'native';
  const text = place.path ?? place.url;
  if (/^(node:|<node_internals>|chrome-extension:|extensions::)/.test(text) || place.inner && !/[\\/]/.test(text)) return 'runtime';
  return /[\\/]node_modules[\\/]/.test(text) ? 'package' : 'own';
}

/** Whether there can be a file for a place. What Node.js has inside is in no file. */
export const isFile = place => Boolean(place) && !place.inner && (place.path !== undefined || !/^[a-z][\w+.-]+:/i.test(place.url) || place.url.startsWith('file:'));

const matches = ({ name, place }, root, text) => name.toLowerCase().includes(text) || shortPlace(place, root).toLowerCase().includes(text);

/** Which functions a filter shows. */
export function chosen({ functions, root }, filter) {
  const text = filter.trim().toLowerCase();
  return text ? functions.map(row => matches(row, root, text)) : undefined;
}

/** The slowest functions first, with those that called them below. */
export function bottomUp(model, filter) {
  const { functions, parent, fn, self, total } = model, wanted = chosen(model, filter ?? '');
  const nodes = functions.map(() => []);
  for (let i = 1; i < fn.length; i++) nodes[fn[i]].push(i);
  // A row stands for some nodes, and each has what it brings to the row on top.
  const callers = parts => () => {
    const groups = new Map();
    for (const { node, self, total } of parts) {
      const above = parent[node];
      if (above <= 0) continue;
      const list = groups.get(fn[above]);
      if (list) list.push({ node: above, self, total });
      else groups.set(fn[above], [{ node: above, self, total }]);
    }
    return [...groups].map(([number, parts]) => row(number, parts));
  };
  const row = (number, parts, top) => ({ fn: number, name: functions[number].name,
    self: top?.self ?? parts.reduce((sum, { self }) => sum + self, 0), total: top?.total ?? parts.reduce((sum, { total }) => sum + total, 0),
    more: parts.some(({ node }) => parent[node] > 0), children: callers(parts) });
  const inside = i => {
    for (let above = parent[i]; above > 0; above = parent[above]) if (fn[above] === fn[i]) return true;
    return false;
  };
  return functions.flatMap((top, number) => {
    if (!nodes[number].length || !top.total || wanted && !wanted[number]) return [];
    return [row(number, nodes[number].map(node => ({ node, self: self[node], total: inside(node) ? 0 : total[node] })), top)];
  });
}

/** The calls from the start of the program down. */
export function topDown(model, filter) {
  const { functions, parent, fn, self, total } = model, wanted = chosen(model, filter ?? '');
  const below = parent.map(() => []);
  for (let i = 1; i < parent.length; i++) below[parent[i]].push(i);
  // A filter keeps the way to what it finds.
  const kept = wanted && fn.map(number => wanted[number]);
  if (kept) for (let i = parent.length - 1; i > 0; i--) if (kept[i]) kept[parent[i]] = true;
  const called = nodes => {
    const groups = new Map();
    for (const node of nodes) {
      for (const child of below[node]) {
        if (!total[child] || kept && !kept[child]) continue;
        const list = groups.get(fn[child]);
        if (list) list.push(child);
        else groups.set(fn[child], [child]);
      }
    }
    return [...groups].map(([number, nodes]) => ({ fn: number, name: functions[number].name,
      self: nodes.reduce((sum, i) => sum + self[i], 0), total: nodes.reduce((sum, i) => sum + total[i], 0),
      more: nodes.some(i => below[i].some(child => total[child] && (!kept || kept[child]))), children: () => called(nodes) }));
  };
  return called([0]);
}

const units = ['B', 'kB', 'MB', 'GB'];

export function bytes(size) {
  let at = 0;
  while (size >= 1000 && at < units.length - 1) {
    size /= 1000;
    at++;
  }
  return `${at ? size.toFixed(size < 10 ? 2 : 1) : Math.round(size)} ${units[at]}`;
}

export function time(micros) {
  return micros >= 10e6 ? `${(micros / 1e6).toFixed(2)} s` : `${(micros / 1000).toFixed(2)} ms`;
}

export const measure = unit => unit === 'time' ? time : bytes;
export const percent = (part, all) => all ? `${(part / all * 100).toFixed(1)}%` : '';
