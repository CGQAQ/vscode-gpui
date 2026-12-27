// The rows of a graph: each line leads to a later row, and all lines together
// are as short as possible. This is the network simplex method of Gansner,
// Koutsofios, North and Vo in "A Technique for Drawing Directed Graphs".

/** Larger graphs keep the rows that they get at first. */
const LARGE = 700;

/** `lines` are `{ from, to, length, weight }`, and never go in circles. */
export function ranks(count, lines) {
  // One more place before all others holds the parts together.
  const root = count;
  const all = [...lines, ...Array.from({ length: count }, (_, to) => ({ from: root, to, length: 0, weight: 0 }))];
  const near = Array.from({ length: count + 1 }, () => []);
  for (const line of all) {
    near[line.from].push(line);
    near[line.to].push(line);
  }
  const rank = longest(count + 1, all);
  const slack = line => rank[line.to] - rank[line.from] - line.length;
  const tree = tight(root, near, rank, slack);
  if (count <= LARGE) improve(all, near, rank, tree, slack);
  const least = Math.min(...rank.slice(0, count));
  return rank.slice(0, count).map(value => value - least);
}

function longest(count, lines) {
  const rank = new Array(count).fill(0), missing = new Array(count).fill(0);
  const after = Array.from({ length: count }, () => []);
  for (const line of lines) {
    after[line.from].push(line);
    missing[line.to]++;
  }
  const ready = [...missing.keys()].filter(ix => !missing[ix]);
  for (let next; (next = ready.pop()) !== undefined;) {
    for (const { to, length } of after[next]) {
      rank[to] = Math.max(rank[to], rank[next] + length);
      if (!--missing[to]) ready.push(to);
    }
  }
  return rank;
}

/** Lines that are as short as they can be and reach every place once. */
function tight(root, near, rank, slack) {
  const tree = new Set(), inside = new Set([root]);
  for (;;) {
    const next = [...inside];
    while (next.length) {
      const place = next.pop();
      for (const line of near[place]) {
        const other = line.from === place ? line.to : line.from;
        if (inside.has(other) || slack(line)) continue;
        inside.add(other);
        tree.add(line);
        next.push(other);
      }
    }
    if (inside.size === near.length) return tree;
    let least = null;
    for (const place of inside) {
      for (const line of near[place]) {
        if (inside.has(line.from) === inside.has(line.to)) continue;
        if (!least || slack(line) < slack(least)) least = line;
      }
    }
    const move = inside.has(least.to) ? -slack(least) : slack(least);
    for (const place of inside) rank[place] += move;
  }
}

/** The places that hang together with `start` without the line `cut`. */
function side(start, cut, near, tree) {
  const found = new Set([start]), next = [start];
  while (next.length) {
    const place = next.pop();
    for (const line of near[place]) {
      if (line === cut || !tree.has(line)) continue;
      const other = line.from === place ? line.to : line.from;
      if (!found.has(other)) {
        found.add(other);
        next.push(other);
      }
    }
  }
  return found;
}

function improve(all, near, rank, tree, slack) {
  // Every exchange makes the sum smaller or keeps it.
  for (let step = 0, idle = 0; step < 400 && idle < 40; step++) {
    let done = true;
    for (const line of tree) {
      const head = side(line.to, line, near, tree);
      let gain = 0, next = null;
      for (const other of all) {
        const from = head.has(other.from);
        if (from === head.has(other.to)) continue;
        gain += from ? -other.weight : other.weight;
        if (from && (!next || slack(other) < slack(next))) next = other;
      }
      if (gain >= 0 || !next) continue;
      const move = slack(next);
      for (const place of head) rank[place] += move;
      tree.delete(line);
      tree.add(next);
      idle = move ? 0 : idle + 1;
      done = false;
      break;
    }
    if (done) return;
  }
}
