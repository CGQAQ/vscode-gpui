// Heap snapshots: everything that was in the memory of a program, and what
// holds it there. V8 writes them as long lists of numbers.

const OWN = -1;

/** What an object is counted as. */
function classOf(type, name) {
  switch (type) {
    case 'hidden': case 'object shape': return '(system)';
    case 'object': case 'native': return name.startsWith('<') ? name.split(' ')[0].replace(/>?$/, '>') : name || '(object)';
    case 'code': return '(compiled code)';
    case 'closure': return 'Function';
    case 'regexp': return 'RegExp';
    default: return `(${type})`;
  }
}

const PAIR = /^\d+ \/ part of key \(.*? @\d+\) -> value \(.*? @\d+\) pair in WeakMap \(table @(\d+)\)$/;

export class Snapshot {
  constructor(text) {
    let file;
    try { file = JSON.parse(text); } catch { throw new Error('This file is not a whole heap snapshot.'); }
    const { meta } = file?.snapshot ?? {};
    if (!meta?.node_fields || !Array.isArray(file.nodes)) throw new Error('This file is not a heap snapshot.');
    this.strings = file.strings;
    this.#read(file, meta);
    this.#dominate();
    this.#keep();
    this.#count();
  }

  #read({ nodes, edges }, { node_fields, node_types, edge_fields, edge_types }) {
    const wide = node_fields.length, long = edge_fields.length, count = this.count = nodes.length / wide, links = this.links = edges.length / long;
    const field = name => node_fields.indexOf(name), part = name => edge_fields.indexOf(name);
    const types = this.types = node_types[field('type')], ways = this.ways = edge_types[part('type')];
    const list = (Kind, at) => Kind.from({ length: count }, (_, i) => nodes[i * wide + at]);
    this.type = list(Uint8Array, field('type'));
    this.name = list(Uint32Array, field('name'));
    this.id = list(Float64Array, field('id'));
    this.size = list(Float64Array, field('self_size'));
    /** Where the links of each object start. */
    this.first = new Uint32Array(count + 1);
    for (let i = 0; i < count; i++) this.first[i + 1] = this.first[i] + nodes[i * wide + field('edge_count')];
    this.way = new Uint8Array(links);
    this.label = new Uint32Array(links);
    this.to = new Uint32Array(links);
    const [type, name, to] = ['type', 'name_or_index', 'to_node'].map(part);
    for (let i = 0; i < links; i++) {
      this.way[i] = edges[i * long + type];
      this.label[i] = edges[i * long + name];
      this.to[i] = edges[i * long + to] / wide;
    }
    // The same the other way round: who has a link to an object.
    const start = this.start = new Uint32Array(count + 1);
    for (const to of this.to) start[to + 1]++;
    for (let i = 0; i < count; i++) start[i + 1] += start[i];
    const next = start.slice();
    this.from = new Uint32Array(links);
    this.by = new Uint32Array(links);
    for (let i = 0; i < count; i++) {
      for (let link = this.first[i]; link < this.first[i + 1]; link++) {
        const at = next[this.to[link]]++;
        this.from[at] = i;
        this.by[at] = link;
      }
    }
    const weak = ways.indexOf('weak'), shortcut = ways.indexOf('shortcut'), inner = ways.indexOf('internal');
    const tables = new Map();
    /** Whether a link keeps an object in the memory. */
    this.holds = (node, link) => {
      const way = this.way[link];
      if (way === weak || this.to[link] === node) return false;
      if (way === shortcut) return node === 0;
      if (way !== inner) return true;
      // The value of a WeakMap lives as long as its key, and the table doesn't matter.
      const label = this.label[link];
      if (!tables.has(label)) tables.set(label, Number(PAIR.exec(this.strings[label])?.[1] ?? OWN));
      return tables.get(label) !== this.id[node];
    };
    this.object = new Uint8Array(types.map(type => type !== 'synthetic'));
  }

  /** Finds for each object the last one that all ways to it from the root go through. */
  #dominate() {
    const { count, first, to, start, from, by, holds } = this;
    const place = new Int32Array(count).fill(OWN), order = new Uint32Array(count), next = first.slice(0, count), stack = [0], seen = new Uint8Array(count);
    let done = 0;
    seen[0] = 1;
    while (stack.length) {
      const node = stack.at(-1);
      if (next[node] < first[node + 1]) {
        const link = next[node]++, child = to[link];
        if (!seen[child] && holds(node, link)) {
          seen[child] = 1;
          stack.push(child);
        }
        continue;
      }
      stack.pop();
      place[node] = done;
      order[done++] = node;
    }
    // Everything below is by place in this order, in which the root is the last.
    const above = new Int32Array(done).fill(OWN), root = done - 1;
    above[root] = root;
    const meet = (a, b) => {
      while (a !== b) {
        while (a < b) a = above[a];
        while (b < a) b = above[b];
      }
      return a;
    };
    const wanted = new Uint8Array(done).fill(1);
    for (let changed = true; changed;) {
      changed = false;
      for (let at = root - 1; at >= 0; at--) {
        if (!wanted[at]) continue;
        wanted[at] = 0;
        const node = order[at];
        let best = OWN;
        for (let i = start[node]; i < start[node + 1]; i++) {
          const other = place[from[i]];
          if (other === OWN || above[other] === OWN || !holds(from[i], by[i])) continue;
          best = best === OWN ? other : meet(best, other);
          if (best === root) break;
        }
        if (best === OWN || best === above[at]) continue;
        above[at] = best;
        changed = true;
        for (let link = first[node]; link < first[node + 1]; link++) if (place[to[link]] >= 0) wanted[place[to[link]]] = 1;
      }
    }
    Object.assign(this, { order: order.subarray(0, done), place, above });
  }

  /** What would be free without each object. */
  #keep() {
    const { order, above, size, count } = this, kept = this.kept = Float64Array.from(size);
    // Nothing holds these, so they count for nothing else.
    for (let at = 0; at < order.length - 1; at++) kept[order[above[at]]] += kept[order[at]];
    this.distance = new Int32Array(count).fill(OWN);
  }

  #count() {
    const { count, type, name, types, strings, size, kept, order, above, object } = this;
    const numbers = new Map(), classes = this.classes = [], kind = this.kind = new Int32Array(count).fill(OWN);
    const known = new Map();
    for (let i = 0; i < count; i++) {
      if (!object[type[i]]) continue;
      const word = types[type[i]], key = word === 'object' || word === 'native' ? type[i] + name[i] * 64 : -1 - type[i];
      if (!known.has(key)) {
        const text = classOf(word, strings[name[i]]);
        if (!numbers.has(text)) {
          numbers.set(text, classes.length);
          classes.push({ name: text, count: 0, size: 0, kept: 0 });
        }
        known.set(key, numbers.get(text));
      }
      const at = kind[i] = known.get(key);
      classes[at].count++;
      classes[at].size += size[i];
    }
    // An object inside of another one of its class counts with that one.
    const inside = new Uint8Array(classes.length), head = new Int32Array(order.length).fill(OWN), next = new Int32Array(order.length).fill(OWN);
    for (let at = 0; at < order.length - 1; at++) {
      next[at] = head[above[at]];
      head[above[at]] = at;
    }
    const rest = [order.length - 1], ends = [];
    while (rest.length) {
      const at = rest.pop();
      if (at < 0) {
        inside[ends.pop()] = 0;
        continue;
      }
      const own = kind[order[at]];
      if (own !== OWN && !inside[own]) {
        classes[own].kept += kept[order[at]];
        inside[own] = 1;
        ends.push(own);
        rest.push(OWN);
      }
      for (let child = head[at]; child !== OWN; child = next[child]) rest.push(child);
    }
  }

  /** What a page shows first. */
  overview() {
    const total = this.size.reduce((sum, size) => sum + size, 0);
    return { unit: 'objects', all: total, count: this.count, classes: this.classes.map((row, id) => ({ id, ...row })) };
  }

  #describe(node, label) {
    const { types, type, strings, name, id, size, kept, kind, classes } = this, word = types[type[node]], text = strings[name[node]] ?? '';
    const shown = word.includes('string') ? JSON.stringify(text.length > 200 ? text.slice(0, 200) + '…' : text)
      : word === 'closure' ? `${text || '(anonymous)'}()` : text || classes[kind[node]]?.name || `(${word})`;
    return { node, label, name: shown, type: word, id: id[node], size: size[node], kept: kept[node], more: this.first[node + 1] > this.first[node], held: this.start[node + 1] > this.start[node] };
  }

  #label(link) {
    const way = this.ways[this.way[link]], label = this.label[link];
    return way === 'element' || way === 'hidden' ? `[${label}]` : this.strings[label];
  }

  #page(list, from, limit) {
    list.sort((a, b) => this.kept[b.node] - this.kept[a.node] || a.node - b.node);
    return { rows: list.slice(from, from + limit).map(({ node, label, dim }) => ({ ...this.#describe(node, label), ...dim && { dim } })), rest: Math.max(0, list.length - from - limit) };
  }

  /** The objects of a class, the biggest first. */
  objects(kind, from = 0, limit = 100) {
    const list = [];
    this.kind.forEach((own, node) => { if (own === kind) list.push({ node }); });
    return this.#page(list, from, limit);
  }

  /** What an object has links to. */
  content(node, from = 0, limit = 100) {
    const list = [];
    for (let link = this.first[node]; link < this.first[node + 1]; link++) {
      if (this.ways[this.way[link]] !== 'weak') list.push({ node: this.to[link], label: this.#label(link), dim: this.ways[this.way[link]] === 'internal' });
    }
    return this.#page(list, from, limit);
  }

  /** What has links to an object, the nearest to the root first. */
  holders(node, from = 0, limit = 100) {
    const list = [];
    for (let i = this.start[node]; i < this.start[node + 1]; i++) {
      const link = this.by[i];
      if (this.holds(this.from[i], link)) list.push({ node: this.from[i], label: this.#label(link), dim: this.ways[this.way[link]] === 'internal' });
    }
    const near = this.#distances();
    list.sort((a, b) => near(a.node) - near(b.node) || a.node - b.node);
    return { rows: list.slice(from, from + limit).map(({ node, label, dim }) => ({ ...this.#describe(node, label), ...dim && { dim } })), rest: Math.max(0, list.length - from - limit) };
  }

  /** How many steps each object is away from the root. */
  #distances() {
    const { distance, first, to, holds } = this;
    if (distance[0] === OWN) {
      const line = [0];
      distance[0] = 0;
      for (let i = 0; i < line.length; i++) {
        const node = line[i];
        for (let link = first[node]; link < first[node + 1]; link++) {
          if (distance[to[link]] !== OWN || !holds(node, link)) continue;
          distance[to[link]] = distance[node] + 1;
          line.push(to[link]);
        }
      }
    }
    return node => distance[node] === OWN ? Infinity : distance[node];
  }
}
