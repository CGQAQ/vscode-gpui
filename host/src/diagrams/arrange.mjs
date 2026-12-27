// Where the parts of a graph stand. They are in rows, so that most lines lead
// the same way, with few crossings, and the parts of a group stay together.
// The steps are those of Sugiyama, Tagawa and Toda. The code counts in rows
// from top to bottom and turns the result at the end.
import { ranks } from './ranks.mjs';
import { spread } from './spread.mjs';

/** Half of the room beside a part, and beside a line. */
const BESIDE = 25, LINE = 10;
/** With more bends than this, a line can have several of them. */
const MANY = 1200;

/**
 * - `nodes`: `{ id, width, height, group? }`
 * - `lines`: `{ from, to, length?, label?: { width, height } }`, also from and to groups
 * - `groups`: `{ id, group?, title: { width, height } }`
 *
 * The result has the middle of each node, the corner and the size of each
 * group, and for each line its points and the middle of its label.
 */
export function arrange({ nodes, lines, groups = [], direction = 'TB', beside = 50, between = 50, padding = 8 }) {
  const sideways = direction === 'LR' || direction === 'RL';
  const turned = size => size && (sideways ? { width: size.height, height: size.width } : size);
  const graph = new Graph(nodes, lines, groups, turned);
  graph.rows();
  graph.fill();
  order(graph);
  const across = columns(graph, { beside: beside / 2, padding, sideways });
  const along = heights(graph, { between, padding, sideways });
  return result(graph, across, along, { direction, sideways });
}

class Graph {
  constructor(nodes, lines, groups, turned) {
    this.groups = groups.map(({ id, group, title }) => ({ id, group, title: title ?? { width: 0, height: 0 }, parts: 0 }));
    this.group = new Map(this.groups.map(group => [group.id, group]));
    for (const group of this.groups) group.parent = this.group.get(group.group) ?? null;
    this.nodes = nodes.map(({ id, width, height, group }) => ({
      id, ...turned({ width, height }), parent: this.group.get(group) ?? null, loops: [],
    }));
    for (const node of this.nodes) for (const group of above(node)) group.parts++;
    // Nothing can hold the room of a group without parts.
    for (const group of this.groups.filter(({ parts }) => !parts)) {
      group.alone = { id: group.id, ...turned({ width: group.title.width + 40, height: group.title.height + 30 }), parent: group.parent, loops: [], group };
      this.nodes.push(group.alone);
    }
    this.node = new Map(this.nodes.map(node => [node.id, node]));
    this.lines = lines.map((line, index) => ({
      index, length: line.length ?? 1, label: turned(line.label) ?? null, bends: [], back: false,
      ends: [line.from, line.to].map(id => this.node.get(id) ?? this.group.get(id)),
    }));
    for (const line of this.lines) {
      const [from, to] = line.ends;
      if (from === to && this.node.has(from.id)) {
        line.loop = true;
        from.loops.push(line);
      }
      // A group and something in it.
      else if (from === to || holds(from, to) || holds(to, from)) line.inside = true;
    }
  }

  /** Give each node its row. Labels are in the rows between. */
  rows() {
    const place = new Map(this.nodes.map((node, index) => [node, index]));
    let count = this.nodes.length;
    const starts = new Map(), ends = new Map();
    const rules = [];
    for (const { ends: [from, to] } of this.lines) {
      if (this.group.get(from.id) === from && !place.has(from) && !ends.has(from)) ends.set(from, count++);
      if (this.group.get(to.id) === to && !place.has(to) && !starts.has(to)) starts.set(to, count++);
    }
    for (const node of this.nodes) {
      for (const group of above(node)) {
        if (starts.has(group)) rules.push({ from: starts.get(group), to: place.get(node), length: 0, weight: 0 });
        if (ends.has(group)) rules.push({ from: place.get(node), to: ends.get(group), length: 0, weight: 0 });
      }
    }
    const after = Array.from({ length: count + this.groups.length * 2 }, () => []);
    for (const rule of rules) after[rule.from].push(rule.to);
    const leads = (from, to) => {
      const seen = new Set([from]), next = [from];
      while (next.length) {
        const step = next.pop();
        if (step === to) return true;
        for (const other of after[step]) if (!seen.has(other)) {
          seen.add(other);
          next.push(other);
        }
      }
      return false;
    };
    const extra = map => group => {
      if (!map.has(group)) {
        map.set(group, count++);
        for (const node of this.nodes) {
          if (!holds(group, node)) continue;
          const rule = map === starts
            ? { from: starts.get(group), to: place.get(node), length: 0, weight: 0 }
            : { from: place.get(node), to: ends.get(group), length: 0, weight: 0 };
          rules.push(rule);
          after[rule.from].push(rule.to);
        }
      }
      return map.get(group);
    };
    const first = end => place.get(end) ?? extra(starts)(end), last = end => place.get(end) ?? extra(ends)(end);
    for (const line of this.lines) {
      if (line.loop || line.inside) continue;
      const [from, to] = line.ends;
      // A line that would close a circle counts the other way round.
      if (leads(first(to), last(from))) line.back = true;
      const [start, end] = line.back ? [last(to), first(from)] : [last(from), first(to)];
      if (line.back && leads(end, start)) {
        line.inside = true;
        continue;
      }
      rules.push({ from: start, to: end, length: 2 * line.length, weight: 1 });
      after[start].push(end);
    }
    const rows = ranks(count, rules);
    this.nodes.forEach((node, index) => node.row = rows[index]);
    const least = Math.min(...this.nodes.map(node => node.row));
    for (const node of this.nodes) node.row -= least;
    for (const group of this.groups) {
      if (group.alone) continue;
      const inside = this.nodes.filter(node => holds(group, node)).map(node => node.row);
      [group.first, group.last] = [Math.min(...inside), Math.max(...inside)];
    }
  }

  /** The things in each row: nodes, the bends of longer lines, and one mark for each group. */
  fill() {
    const count = Math.max(0, ...this.nodes.map(node => node.row)) + 1;
    this.row = Array.from({ length: count }, () => []);
    this.links = Array.from({ length: count }, () => []);
    const add = (row, thing) => {
      this.row[row].push(thing);
      return Object.assign(thing, { row, up: [], down: [] });
    };
    for (const node of this.nodes) node.thing = add(node.row, { kind: 'node', node, parent: node.parent, height: node.height });
    for (const group of this.groups) {
      if (group.alone) continue;
      group.marks = [];
      for (let row = group.first; row <= group.last; row++) group.marks.push(add(row, { kind: 'mark', parent: group, height: 0 }));
    }
    for (const line of this.lines) {
      if (line.loop || line.inside) continue;
      const [from, to] = line.back ? [...line.ends].reverse() : line.ends;
      const start = from.thing ?? from.alone?.thing ?? from.marks.at(-1), end = to.thing ?? to.alone?.thing ?? to.marks[0];
      const [ups, downs] = [above(from), above(to)];
      const middle = start.row + ((end.row - start.row) >> 2) * 2 + 1;
      let last = start;
      for (let row = start.row + 1; row < end.row; row++) {
        const parent = ups.find(group => !downs.includes(group) && row <= group.last)
          ?? downs.find(group => !ups.includes(group) && row >= group.first)
          ?? ups.find(group => downs.includes(group)) ?? null;
        const label = row === middle ? line.label : null;
        const bend = add(row, { kind: 'bend', line, label, parent, height: label?.height ?? 0 });
        line.bends.push(bend);
        this.link(last, bend);
        last = bend;
      }
      this.link(last, end);
    }
  }

  link(from, to) {
    from.down.push(to);
    to.up.push(from);
    this.links[from.row].push([from, to]);
  }
}

/** The groups around a part, the closest first. */
function above(part) {
  const found = [];
  for (let group = part.parent; group; group = group.parent) found.push(group);
  return found;
}

const holds = (group, part) => above(part).includes(group);

// The order in the rows.

function order(graph) {
  start(graph);
  number(graph);
  graph.groups.forEach((group, index) => group.place = index);
  let best = null, least = Infinity;
  const keep = () => {
    const count = crossings(graph);
    if (count >= least) return false;
    [least, best] = [count, graph.row.map(row => [...row])];
    return true;
  };
  arrangeAll(graph, thing => [thing.at]);
  keep();
  for (let sweep = 0, idle = 0; sweep < 24 && idle < 6 && least; sweep++) {
    if (sweep < 12) placeGroups(graph);
    const down = sweep % 2 === 0;
    const rows = down ? graph.row : [...graph.row].reverse();
    rows.forEach((row, index) => sort(row, index && (thing => (down ? thing.up : thing.down).map(({ at }) => at))));
    swap(graph);
    idle = keep() ? 0 : idle + 1;
  }
  graph.row = best;
  number(graph);
}

const number = graph => graph.row.forEach(row => row.forEach((thing, at) => thing.at = at));
const arrangeAll = (graph, near) => graph.row.forEach(row => sort(row, near));

/** Follow the lines from the first rows, so that neighbors start close to each other. */
function start(graph) {
  const seen = new Set(), rows = graph.row.map(() => []);
  const visit = first => {
    const next = [first];
    while (next.length) {
      const thing = next.pop();
      if (seen.has(thing)) continue;
      seen.add(thing);
      rows[thing.row].push(thing);
      for (let ix = thing.down.length - 1; ix >= 0; ix--) next.push(thing.down[ix]);
    }
  };
  for (const row of graph.row) for (const thing of row) visit(thing);
  graph.row = rows;
}

/** Groups beside each other have the same order in all rows. */
function placeGroups(graph) {
  const sums = new Map();
  for (const row of graph.row) {
    for (const thing of row) {
      for (const group of above(thing)) {
        const sum = sums.get(group) ?? [0, 0];
        sum[0] += (thing.at + 0.5) / row.length;
        sum[1]++;
        sums.set(group, sum);
      }
    }
  }
  const middle = group => { const [sum, count] = sums.get(group) ?? [0, 1]; return sum / count; };
  const sorted = [...graph.groups].sort((a, b) => middle(a) - middle(b) || a.place - b.place);
  sorted.forEach((group, index) => group.place = index);
}

/** Sort a row by the middle of the neighbors. What has none keeps its place. */
function sort(row, near) {
  const inside = new Map();
  for (const thing of row) {
    thing.key = near ? mean(near(thing)) : thing.at;
    let child = { thing, key: thing.key, count: thing.key === null ? 0 : 1, place: -1, at: thing.at };
    for (const group of [...above(thing), null]) {
      const known = inside.get(group);
      if (known) {
        known.children.push(child);
        break;
      }
      const box = { children: [child], place: group?.place, at: thing.at };
      inside.set(group, box);
      child = box;
    }
  }
  const sorted = box => {
    if (box.thing) return [box.thing];
    const lists = new Map(box.children.map(child => [child, sorted(child)]));
    for (const child of box.children) {
      if (child.thing) continue;
      const known = lists.get(child).filter(thing => thing.key !== null);
      child.count = known.length;
      child.key = mean(known.map(thing => thing.key));
      child.at = Math.min(...lists.get(child).map(thing => thing.at));
    }
    even(box.children);
    const placed = box.children.filter(child => child.key !== null)
      .sort((a, b) => a.key - b.key || (a.place >= 0 && b.place >= 0 ? a.place - b.place : a.at - b.at));
    for (const child of box.children.filter(child => child.key === null).sort((a, b) => a.at - b.at)) {
      const before = box.children.filter(other => other.at < child.at).length;
      // A group can only go between those that are beside it anyway.
      let at = Math.min(before, placed.length);
      if (!child.thing) {
        const [low, high] = [placed.findLastIndex(other => !other.thing && other.place < child.place) + 1, placed.findIndex(other => !other.thing && other.place > child.place)];
        at = Math.min(Math.max(at, low), high < 0 ? placed.length : high);
      }
      placed.splice(at, 0, child);
    }
    return placed.flatMap(child => lists.get(child));
  };
  if (!row.length) return;
  const all = sorted(inside.get(null));
  all.forEach((thing, at) => {
    row[at] = thing;
    thing.at = at;
  });
}

const mean = list => list.length ? list.reduce((sum, value) => sum + value, 0) / list.length : null;

/** The keys of groups must grow in the order that they have in all rows. */
function even(children) {
  const groups = children.filter(child => !child.thing && child.key !== null).sort((a, b) => a.place - b.place);
  const runs = [];
  for (const child of groups) {
    let run = { sum: child.key, items: [child] };
    while (runs.length && runs.at(-1).sum / runs.at(-1).items.length > run.sum / run.items.length) {
      const before = runs.pop();
      run = { sum: before.sum + run.sum, items: [...before.items, ...run.items] };
    }
    runs.push(run);
  }
  for (const { sum, items } of runs) for (const child of items) child.key = sum / items.length;
}

function crossings(graph) {
  let count = 0;
  graph.links.forEach((links, row) => {
    if (links.length < 2) return;
    const sorted = links.map(([from, to]) => [from.at, to.at]).sort((a, b) => a[0] - b[0] || a[1] - b[1]);
    const tree = new Array(graph.row[row + 1].length + 1).fill(0);
    sorted.forEach(([, to], done) => {
      let before = 0;
      for (let ix = to + 1; ix; ix -= ix & -ix) before += tree[ix];
      count += done - before;
      for (let ix = to + 1; ix < tree.length; ix += ix & -ix) tree[ix]++;
    });
  });
  return count;
}

/** Exchange neighbors while this takes crossings away. */
function swap(graph) {
  const crossed = (left, right) => {
    let count = 0;
    for (const a of left) for (const b of right) if (a.at > b.at) count++;
    return count;
  };
  for (let round = 0; round < 4; round++) {
    let better = false;
    for (const row of graph.row) {
      for (let at = 0; at + 1 < row.length; at++) {
        const [a, b] = [row[at], row[at + 1]];
        if (a.parent !== b.parent) continue;
        const gain = crossed(a.up, b.up) + crossed(a.down, b.down) - crossed(b.up, a.up) - crossed(b.down, a.down);
        if (gain <= 0) continue;
        [row[at], row[at + 1], a.at, b.at] = [b, a, at + 1, at];
        better = true;
      }
    }
    if (!better) return;
  }
}

// The places in the rows.

function columns(graph, { beside, padding, sideways }) {
  let variables = 0;
  const add = () => variables++;
  const things = graph.row.flat();
  for (const thing of things) {
    thing.variable = add();
    [thing.left, thing.right] = extent(thing);
  }
  const walls = new Map();
  for (const group of graph.groups) {
    if (group.alone) continue;
    const { width, height } = group.title;
    walls.set(group, { left: add(), right: add(), before: padding + (sideways ? height : 0), after: padding, least: sideways ? 0 : width + 2 * padding });
  }
  const rules = new Map();
  const rule = (before, after, gap) => {
    const own = rules.get(before) ?? new Map();
    own.set(after, Math.max(own.get(after) ?? 0, gap));
    rules.set(before, own);
  };
  for (const row of graph.row) {
    let last = null;
    const inside = [];
    const put = (variable, left, right, room, wall) => {
      if (last) rule(last.variable, variable, last.right + left + (last.wall || wall === 'end' ? 0 : last.room + room));
      last = { variable, right, room, wall: wall === 'start' };
    };
    const leave = () => {
      const { right, after } = walls.get(inside.pop());
      put(right, after, 0, LINE, 'end');
    };
    for (const thing of row) {
      const path = above(thing).reverse();
      while (inside.length && inside.at(-1) !== path[inside.length - 1]) leave();
      while (inside.length < path.length) {
        const group = path[inside.length];
        inside.push(group);
        put(walls.get(group).left, 0, walls.get(group).before, LINE, 'start');
      }
      // The mark of a group can be anywhere between its walls.
      if (thing.kind === 'mark') {
        rule(walls.get(thing.parent).left, thing.variable, 0);
        rule(thing.variable, walls.get(thing.parent).right, 0);
        continue;
      }
      const room = thing.kind === 'node' ? beside : LINE;
      put(thing.variable, thing.left, thing.right, room);
    }
    while (inside.length) leave();
  }
  for (const { left, right, least } of walls.values()) rule(left, right, least);
  straighten(graph, things, rules);

  // Lines pull their ends together, and more so where they pass by.
  const pulls = [];
  for (const links of graph.links) {
    for (const [from, to] of links) {
      if (from.variable === to.variable) continue;
      const bends = (from.kind === 'bend') + (to.kind === 'bend');
      pulls.push({ from: from.variable, to: to.variable, weight: [1, 2, 8][bends] });
    }
  }
  const sides = [...walls.values()].map(({ left, right }) => ({ from: left, to: right, weight: 0.05 }));
  const first = new Map();
  for (const thing of things) first.set(thing.variable, Math.min(first.get(thing.variable) ?? Infinity, thing.row));
  // A line to a group leads to its middle.
  for (const thing of things) {
    if (thing.kind !== 'mark' || !(thing.up.length + thing.down.length)) continue;
    const { left, right } = walls.get(thing.parent);
    pulls.push({ from: left, to: thing.variable, weight: 1 }, { from: thing.variable, to: right, weight: 1 });
  }
  const used = [...new Set([...first.keys(), ...sides.flatMap(({ from, to }) => [from, to])])];
  const index = new Map(used.map((variable, ix) => [variable, ix]));
  const list = [];
  for (const [before, own] of rules) for (const [after, gap] of own) if (before !== after) list.push({ before: index.get(before), after: index.get(after), gap });
  let ups, downs, weights, x = tightly(used.length, list);
  // At the end, short distances count more than long ones. That makes most
  // lines straight, where before all of them are a bit askew.
  const weigh = strict => {
    [ups, downs, weights] = [used.map(() => []), used.map(() => []), used.map(() => 0.01)];
    for (const { from, to, weight } of [...pulls, ...sides]) {
      const [a, b] = [index.get(from), index.get(to)];
      const own = strict ? weight * 40 / Math.max(4, Math.abs(x[a] - x[b])) : weight;
      downs[a].push([b, own]);
      ups[b].push([a, own]);
      weights[a] += own;
      weights[b] += own;
    }
  };
  weigh(false);
  const byRow = [...used.keys()].sort((a, b) => (first.get(used[a]) ?? 0) - (first.get(used[b]) ?? 0));
  const wishes = (order, sources) => {
    const wish = [...x];
    for (const ix of order) {
      let sum = 0, weight = 0;
      for (const near of sources) for (const [other, pull] of near[ix]) {
        sum += pull * wish[other];
        weight += pull;
      }
      if (weight) wish[ix] = sum / weight;
    }
    return wish;
  };
  const rounds = used.length > MANY ? 4 : 24;
  for (let round = 0; round < rounds; round++) {
    const late = round >= rounds / 3;
    if (round >= rounds / 2) weigh(true);
    const down = round % 2 === 0;
    const wish = wishes(down ? byRow : [...byRow].reverse(), late ? [ups, downs] : [down ? ups : downs]);
    x = spread(wish, weights, list);
  }
  x = align(x, weights, list, pulls.map(({ from, to }) => [index.get(from), index.get(to)]));
  for (const thing of things) thing.x = x[index.get(thing.variable)];
  return walls;
}

/** What is almost in a line gets into it. */
function align(x, weights, list, pulls) {
  if (x.length > MANY) return x;
  const rules = new Map();
  for (const { before, after, gap } of list) rules.set(before, (rules.get(before) ?? new Map()).set(after, gap));
  const same = [...x.keys()], far = ([a, b]) => Math.abs(x[a] - x[b]);
  for (const pull of pulls.filter(pull => far(pull) < 14).sort((a, b) => far(a) - far(b))) {
    const [stays, goes] = pull.map(ix => same[ix]);
    if (stays === goes || leads(rules, stays, goes) || leads(rules, goes, stays)) continue;
    unite(rules, stays, goes);
    same.forEach((own, ix) => { if (own === goes) same[ix] = stays; });
  }
  const kept = [...new Set(same)], place = new Map(kept.map((ix, at) => [ix, at]));
  const sums = kept.map(() => [0, 0]);
  same.forEach((own, ix) => {
    const sum = sums[place.get(own)];
    sum[0] += x[ix] * weights[ix];
    sum[1] += weights[ix];
  });
  const left = [...rules].flatMap(([before, own]) => [...own].map(([after, gap]) => ({ before: place.get(before), after: place.get(after), gap })));
  const result = spread(sums.map(([sum, weight]) => sum / weight), sums.map(([, weight]) => weight), left);
  return same.map(own => result[place.get(own)]);
}

/** Whether rules lead from one variable to another. */
function leads(rules, from, to) {
  const seen = new Set([from]), next = [from];
  while (next.length) {
    for (const other of rules.get(next.pop())?.keys() ?? []) {
      if (other === to) return true;
      if (!seen.has(other)) {
        seen.add(other);
        next.push(other);
      }
    }
  }
  return false;
}

/** Give the rules of a variable to another one. */
function unite(rules, stays, goes) {
  const own = rules.get(stays) ?? new Map();
  for (const [after, gap] of rules.get(goes) ?? []) own.set(after, Math.max(own.get(after) ?? 0, gap));
  rules.set(stays, own);
  rules.delete(goes);
  for (const after of rules.values()) {
    if (!after.has(goes)) continue;
    after.set(stays, Math.max(after.get(stays) ?? 0, after.get(goes)));
    after.delete(goes);
  }
}

/** How far a thing reaches to both sides. Lines to itself are on the right of a node. */
function extent(thing) {
  if (thing.kind === 'node') {
    const { width, loops } = thing.node;
    let right = width / 2;
    for (const line of loops) {
      right += 28 + (line.label?.width ?? 0);
      line.far = right;
    }
    return [width / 2, right];
  }
  const width = thing.label?.width ?? 0;
  return [width / 2, width / 2];
}

/** All bends of a line are below each other, unless that leads in a circle. */
function straighten(graph, things, rules) {
  if (things.length > MANY) return;
  for (const { bends } of graph.lines) {
    for (let ix = 1; ix < bends.length; ix++) {
      const [stays, goes] = [bends[ix - 1].variable, bends[ix].variable];
      if (stays === goes || leads(rules, stays, goes) || leads(rules, goes, stays)) continue;
      unite(rules, stays, goes);
      bends[ix].variable = stays;
    }
  }
}

/** As far to the left as the rules allow. */
function tightly(count, rules) {
  const x = new Array(count).fill(0), missing = new Array(count).fill(0);
  const after = Array.from({ length: count }, () => []);
  for (const rule of rules) {
    after[rule.before].push(rule);
    missing[rule.after]++;
  }
  const ready = [...missing.keys()].filter(ix => !missing[ix]);
  for (let next; (next = ready.pop()) !== undefined;) {
    for (const rule of after[next]) {
      x[rule.after] = Math.max(x[rule.after], x[next] + rule.gap);
      if (!--missing[rule.after]) ready.push(rule.after);
    }
  }
  return x;
}

/** The top and the bottom of each row. */
function heights(graph, { between, padding, sideways }) {
  const count = graph.row.length;
  const height = graph.row.map(row => Math.max(0, ...row.map(thing => thing.height)));
  const before = new Array(count).fill(0), after = new Array(count).fill(0), more = new Array(count).fill(0);
  const deepest = [...graph.groups].filter(group => !group.alone).sort((a, b) => above(b).length - above(a).length);
  for (const group of deepest) {
    const children = deepest.filter(other => other.parent === group);
    group.before = padding + (sideways ? 0 : group.title.height) + Math.max(0, ...children.filter(({ first }) => first === group.first).map(child => child.before));
    group.after = padding + Math.max(0, ...children.filter(({ last }) => last === group.last).map(child => child.after));
    before[group.first] = Math.max(before[group.first], group.before);
    after[group.last] = Math.max(after[group.last], group.after);
  }
  let rows;
  // Long lines across need more room, or they pass through what is beside them.
  const wide = graph.links.map(links => Math.max(0, ...links.map(([from, to]) => Math.abs(from.x - to.x))));
  const extra = wide.map(far => Math.min(50, Math.max(0, far - 160) / 9));
  const place = () => {
    let y = before[0];
    rows = height.map((value, row) => {
      const top = y;
      y += value + more[row];
      const bottom = y;
      y += between / 2 + extra[row] + after[row] + (before[row + 1] ?? 0);
      return { top, bottom, middle: (top + bottom) / 2 };
    });
  };
  place();
  // Titles beside a group that is too short for them.
  if (sideways) for (const group of deepest) {
    const length = rows[group.last].bottom + group.after - rows[group.first].top + group.before;
    const missing = group.title.width + 2 * padding - length;
    if (missing > 0) {
      more[group.last] += missing;
      place();
    }
  }
  return rows;
}

function result(graph, walls, rows, { direction, sideways }) {
  const turn = ([x, y]) => sideways ? [direction === 'RL' ? -y : y, x] : [x, direction === 'BT' ? -y : y];
  const nodes = new Map(), groups = new Map();
  for (const node of graph.nodes) {
    node.at = [node.thing.x, rows[node.row].middle];
    if (!node.group) nodes.set(node.id, turn(node.at));
  }
  const box = (left, top, right, bottom) => {
    const [[a, b], [c, d]] = [turn([left, top]), turn([right, bottom])];
    return { x: Math.min(a, c), y: Math.min(b, d), width: Math.abs(c - a), height: Math.abs(d - b) };
  };
  const deepest = [...graph.groups].sort((a, b) => above(b).length - above(a).length);
  for (const group of deepest) {
    if (group.alone) {
      const { at: [x, y], width, height } = group.alone;
      group.box = [x - width / 2, y - height / 2, x + width / 2, y + height / 2];
    } else {
      // The walls can be further away than what is inside needs.
      const { before, after, least } = walls.get(group);
      let left = Infinity, right = -Infinity;
      for (const row of graph.row) for (const thing of row) {
        if (thing.parent !== group || thing.kind === 'mark') continue;
        left = Math.min(left, thing.x - thing.left - before);
        right = Math.max(right, thing.x + thing.right + after);
      }
      for (const child of deepest) if (child.parent === group) {
        left = Math.min(left, child.box[0] - before);
        right = Math.max(right, child.box[2] + after);
      }
      const missing = Math.max(0, least - (right - left)) / 2;
      group.box = [left - missing, rows[group.first].top - group.before, right + missing, rows[group.last].bottom + group.after];
    }
    groups.set(group.id, box(...group.box));
  }
  const lines = graph.lines.map(line => {
    if (line.loop) {
      const { at: [x, y], height } = line.ends[0];
      const [far, reach] = [x + line.far - (line.label?.width ?? 0) / 2, Math.min(height / 3, 14)];
      return { points: [[x, y - reach], [far - 6, y - reach], [far, y], [far - 6, y + reach], [x, y + reach]].map(turn), label: line.label ? turn([far, y]) : null };
    }
    const ends = line.ends.map(end => end.at ?? end.alone?.at ?? middleOf(end.box));
    if (line.inside) return { points: ends.map(turn), label: turn([(ends[0][0] + ends[1][0]) / 2, (ends[0][1] + ends[1][1]) / 2]) };
    if (line.back) ends.reverse();
    const [from, to] = line.back ? [...line.ends].reverse() : line.ends;
    // A line of a group leaves it straight.
    if (from.marks) ends[0] = [clamp(line.bends[0]?.x ?? ends[1][0], from.box), from.box[3] - 1];
    if (to.marks) ends[1] = [clamp(line.bends.at(-1)?.x ?? ends[0][0], to.box), to.box[1] + 1];
    const points = [ends[0]];
    let label = null;
    for (const { x, row, label: own } of line.bends) {
      const { top, bottom, middle } = rows[row];
      if (own) label = turn([x, middle]);
      if (bottom - top > 8 && !own) points.push([x, top], [x, bottom]);
      else points.push([x, middle]);
    }
    points.push(ends[1]);
    if (line.back) points.reverse();
    return { points: points.map(turn), label };
  });
  return { nodes, groups, lines };
}

const middleOf = ([left, top, right, bottom]) => [(left + right) / 2, (top + bottom) / 2];
const clamp = (x, [left, , right]) => Math.min(Math.max(x, left + 10), right - 10);
