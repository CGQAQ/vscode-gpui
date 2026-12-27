// What a profile says, in lists that a page can show quickly: the functions,
// the tree of calls, and what ran when. Works for the files of Node.js and
// Chrome, also without the places that the debugger adds.

/** What V8 writes for time without a function. */
const IDLE = new Set(['(idle)', '(root)']);
const COLLECTOR = '(garbage collector)';

/** The place that a file names, as `{ path | url, line, column }` that count from 0. */
function placeOf({ callFrame, locations }) {
  const [at] = locations ?? [];
  if (at?.source?.path) return { path: at.source.path, line: Math.max(0, at.lineNumber), column: Math.max(0, at.columnNumber ?? 0), ...at.source.sourceReference && { inner: true } };
  const { url, lineNumber = -1, columnNumber = -1 } = callFrame;
  return url ? { url, line: Math.max(0, lineNumber), column: Math.max(0, columnNumber) } : undefined;
}

/** The functions of a profile, each once, with a number for every node. */
class Functions {
  list = []; #byKey = new Map(); #given = new Map();
  constructor(more) { this.more = more; }

  number(node) {
    const { locationId, callFrame } = node, known = this.more?.locations?.[locationId];
    if (known && this.#given.has(locationId)) return this.#given.get(locationId);
    const place = placeOf(known ?? { callFrame }), name = callFrame.functionName || '(anonymous)';
    const key = JSON.stringify([name, place?.path ?? place?.url, place?.line, place?.column]);
    if (!this.#byKey.has(key)) {
      this.#byKey.set(key, this.list.length);
      this.list.push({ name, place });
    }
    const number = this.#byKey.get(key);
    if (known) this.#given.set(locationId, number);
    return number;
  }
}

/** Adds up what the calls inside of each node took. A parent always comes before its children. */
function totals(parent, self) {
  const total = Float64Array.from(self);
  for (let i = parent.length - 1; i > 0; i--) total[parent[i]] += total[i];
  return total;
}

/** The time of each sample, in the order in which they were taken. */
function moments({ samples = [], timeDeltas = [], startTime, endTime }) {
  let now = 0;
  const times = samples.map((_, i) => now += timeDeltas[i] ?? 0), end = Math.max(endTime - startTime, now);
  if (times.every((time, i) => !i || time >= times[i - 1])) return { samples, times, end };
  // V8 can hand them over in another order.
  const order = times.map((_, i) => i).sort((a, b) => times[a] - times[b]);
  return { samples: order.map(i => samples[i]), times: order.map(i => times[i]), end: Math.max(end, times[order.at(-1)]) };
}

function readTime(profile) {
  const functions = new Functions(profile.$vscode), index = new Map(), order = [];
  const byId = new Map(profile.nodes.map(node => [node.id, node]));
  const children = new Map();
  for (const node of profile.nodes) {
    // Old files name the parent of a node, and new ones its children.
    if (node.parent !== undefined) children.set(node.parent, [...children.get(node.parent) ?? [], node.id]);
    else if (node.children) children.set(node.id, node.children);
  }
  const parent = [], fn = [], rest = [[profile.nodes[0].id, -1]];
  while (rest.length) {
    const [id, above] = rest.pop(), node = byId.get(id);
    if (!node || index.has(id)) continue;
    const at = order.length;
    index.set(id, at);
    order.push(node);
    parent.push(above);
    fn.push(functions.number(node));
    for (const child of (children.get(id) ?? []).toReversed()) rest.push([child, at]);
  }
  const self = new Float64Array(order.length);
  const { samples, times, end } = moments(profile), at = samples.map(id => index.get(id) ?? 0);
  if (samples.length) samples.forEach((_, i) => { self[at[i]] += (times[i + 1] ?? end) - times[i]; });
  else {
    const hits = order.reduce((sum, { hitCount = 0 }) => sum + hitCount, 0) || 1;
    order.forEach(({ hitCount = 0 }, i) => { self[i] = hitCount / hits * end; });
  }
  return { unit: 'time', functions: functions.list, parent, fn, self, end, samples: at, times };
}

function readMemory(profile) {
  const functions = new Functions(profile.$vscode), parent = [], fn = [], self = [], rest = [[profile.head, -1]];
  while (rest.length) {
    const [node, above] = rest.pop(), at = parent.length;
    parent.push(above);
    fn.push(functions.number(node));
    self.push(node.selfSize);
    for (const child of (node.children ?? []).toReversed()) rest.push([child, at]);
  }
  return { unit: 'bytes', functions: functions.list, parent, fn, self: Float64Array.from(self) };
}

/** The bars of a chart, row by row: where each starts and ends, and its node. */
function timeline({ samples, times, all: end, parent, fn, functions }) {
  const rows = [], open = [];
  const close = (from, now) => {
    for (let depth = open.length - 1; depth >= from; depth--) {
      const { start, node } = open[depth];
      if (now > start) (rows[depth] ??= []).push([start, now, node]);
    }
    open.length = Math.min(open.length, from);
  };
  const stackOf = node => {
    const stack = [];
    for (let at = node; at > 0; at = parent[at]) if (!IDLE.has(functions[fn[at]].name)) stack.push(at);
    return stack.reverse();
  };
  let last = [];
  samples.forEach((node, i) => {
    // While V8 tidies up, the program stays where it is.
    const stack = functions[fn[node]].name === COLLECTOR ? [...last, node] : last = stackOf(node);
    let same = 0;
    while (same < stack.length && open[same]?.node === stack[same]) same++;
    close(same, times[i]);
    for (const node of stack.slice(same)) open.push({ start: times[i], node });
  });
  close(0, end);
  for (const row of rows) row?.sort((a, b) => a[0] - b[0]);
  return Array.from(rows, row => row ?? []);
}

/** The bars for a tree without times: each is as wide as what it took. */
function widths({ parent, fn, functions, total }) {
  const rows = [], start = new Float64Array(parent.length), used = new Float64Array(parent.length), depth = new Int32Array(parent.length);
  const children = parent.map(() => []);
  for (let i = 1; i < parent.length; i++) children[parent[i]].push(i);
  for (let at = 0; at < parent.length; at++) {
    // The biggest comes first, since the order says nothing.
    for (const i of children[at].sort((a, b) => total[b] - total[a])) {
      start[i] = start[at] + used[at];
      used[at] += total[i];
      depth[i] = depth[at] + (at === 0 ? 0 : 1);
      if (total[i] && !IDLE.has(functions[fn[i]].name)) (rows[depth[i]] ??= []).push([start[i], start[i] + total[i], i]);
    }
  }
  for (const row of rows) row?.sort((a, b) => a[0] - b[0]);
  return Array.from(rows, row => row ?? []);
}

/** For each function, what it took by itself and with all that it called. */
function sums({ functions, parent, fn, self }, total) {
  const all = functions.map(() => ({ self: 0, total: 0 }));
  for (let i = 0; i < parent.length; i++) {
    all[fn[i]].self += self[i];
    let above = parent[i];
    // A function that calls itself counts once.
    while (above >= 0 && fn[above] !== fn[i]) above = parent[above];
    if (above < 0) all[fn[i]].total += total[i];
  }
  return all;
}

const whole = list => Array.from(list, Math.round);

/** Reads the text of a file. All numbers are microseconds or bytes. */
export function readProfile(text) {
  let profile;
  try { profile = JSON.parse(text); } catch { throw new Error('This file is not a whole profile.'); }
  const model = profile?.nodes?.[0]?.callFrame ? readTime(profile) : profile?.head?.callFrame ? readMemory(profile) : undefined;
  if (!model) throw new Error('This file is not a profile.');
  const { unit, functions, parent, fn, self } = model, total = totals(parent, self);
  const each = sums(model, total);
  return { unit, root: profile.$vscode?.rootPath, parent, fn, self: whole(self), total: whole(total),
    functions: functions.map((row, i) => ({ ...row, self: Math.round(each[i].self), total: Math.round(each[i].total) })),
    all: Math.round(model.end ?? total[0]), ...model.samples?.length && { samples: model.samples, times: whole(model.times) } };
}

/** What the chart of a model shows: rows of bars, each with its start, its end and its node. */
export const barsOf = model => model.samples ? timeline(model) : widths(model);
