// Moves things as little as possible until they no longer overlap. Each thing
// wants to be somewhere, and rules say how far one has to be behind another.
// The result has the smallest sum of squared distances to the wishes. It is
// found as Dwyer, Marriott and Stuckey describe it in "Fast Node Overlap
// Removal": things that touch move together as a block.

const NOTHING = 1e-7;

/**
 * `wishes` and `weights` belong to the things, and each rule is
 * `{ before, after, gap }`. The rules must not go in circles.
 */
export function spread(wishes, weights, rules) {
  const things = wishes.map((wish, index) => ({ wish, weight: weights[index], shift: 0, block: null, rules: [] }));
  for (const thing of things) single(thing);
  const all = rules.map(({ before, after, gap }) => {
    const rule = { before: things[before], after: things[after], gap, holds: false, pull: 0 };
    rule.before.rules.push(rule);
    rule.after.rules.push(rule);
    return rule;
  });
  line(things, all);
  let cost = Infinity;
  for (let round = 0; round < 40; round++) {
    settle(all);
    const next = things.reduce((sum, thing) => sum + thing.weight * (at(thing) - thing.wish) ** 2, 0);
    if (Math.abs(cost - next) < 1e-4) break;
    cost = next;
    // Blocks that would rather be apart.
    for (const block of new Set(things.map(thing => thing.block))) {
      const rule = weakest(block.things[0]);
      if (rule && rule.pull < -NOTHING) divide(rule);
    }
  }
  return things.map(at);
}

const at = thing => thing.block.at + thing.shift;
const room = rule => at(rule.after) - at(rule.before) - rule.gap;

/** A first solution, which needs few changes: everything in its order joins what it would overlap. */
function line(things, rules) {
  const missing = new Map(things.map(thing => [thing, 0]));
  for (const { after } of rules) missing.set(after, missing.get(after) + 1);
  const next = things.filter(thing => !missing.get(thing));
  for (let ix = 0; ix < next.length; ix++) {
    for (const rule of next[ix].rules) {
      if (rule.before !== next[ix]) continue;
      missing.set(rule.after, missing.get(rule.after) - 1);
      if (!missing.get(rule.after)) next.push(rule.after);
    }
    for (let near = next[ix].rules; ;) {
      let worst = null, least = -NOTHING;
      for (const rule of near) {
        if (rule.holds || rule.before.block === rule.after.block || !(room(rule) < least) || missing.get(rule.after)) continue;
        [worst, least] = [rule, room(rule)];
      }
      if (!worst) break;
      join(worst);
      near = next[ix].block.things.flatMap(thing => thing.rules);
    }
  }
}

function settle(rules) {
  // Each step joins two blocks or takes one apart. The limit is for numbers
  // that are too close to each other.
  for (let step = 0; step < rules.length * 4 + 100; step++) {
    let worst = null, least = -NOTHING;
    for (const rule of rules) {
      if (rule.holds) continue;
      const left = room(rule);
      if (left < least) [worst, least] = [rule, left];
    }
    if (!worst) return;
    if (worst.before.block === worst.after.block) {
      const link = between(worst.before, worst.after);
      if (!link) return;
      divide(link);
      if (room(worst) >= -NOTHING) continue;
    }
    join(worst);
  }
}

function single(thing) {
  thing.shift = 0;
  thing.block = { at: thing.wish, things: [thing] };
}

/** Where all things of a block are happiest together. */
function place(block) {
  let sum = 0, weight = 0;
  for (const thing of block.things) {
    sum += thing.weight * (thing.wish - thing.shift);
    weight += thing.weight;
  }
  block.at = sum / weight;
}

function join(rule) {
  const { before, after } = rule;
  let distance = before.shift + rule.gap - after.shift;
  let [stays, comes] = [before.block, after.block];
  if (stays.things.length < comes.things.length) {
    [stays, comes] = [comes, stays];
    distance = -distance;
  }
  for (const thing of comes.things) {
    thing.shift += distance;
    thing.block = stays;
    stays.things.push(thing);
  }
  rule.holds = true;
  place(stays);
}

function divide(rule) {
  rule.holds = false;
  for (const end of [rule.before, rule.after]) {
    const block = { at: 0, things: [] };
    const next = [end];
    const seen = new Set(next);
    while (next.length) {
      const thing = next.pop();
      block.things.push(thing);
      for (const link of thing.rules) {
        const other = link.before === thing ? link.after : link.before;
        if (!link.holds || seen.has(other)) continue;
        seen.add(other);
        next.push(other);
      }
    }
    for (const thing of block.things) thing.block = block;
    place(block);
  }
}

/** The links of a block, from the ends to `start`. */
function links(start) {
  const order = [{ thing: start, link: null, from: null }];
  const seen = new Set([start]);
  for (let ix = 0; ix < order.length; ix++) {
    const from = order[ix];
    for (const link of from.thing.rules) {
      const thing = link.before === from.thing ? link.after : link.before;
      if (!link.holds || seen.has(thing)) continue;
      seen.add(thing);
      order.push({ thing, link, from });
    }
  }
  return order;
}

/** How much the parts on both sides of each link press against each other. */
function pulls(start) {
  const order = links(start);
  const force = new Map();
  for (let ix = order.length - 1; ix >= 0; ix--) {
    const { thing, link, from } = order[ix];
    const own = (force.get(thing) ?? 0) + 2 * thing.weight * (at(thing) - thing.wish);
    if (!link) continue;
    link.pull = link.after === thing ? own : -own;
    force.set(from.thing, (force.get(from.thing) ?? 0) + own);
  }
  return order;
}

function weakest(start) {
  let found = null;
  for (const { link } of pulls(start)) if (link && (!found || link.pull < found.pull)) found = link;
  return found;
}

/** The link to give up so that `after` can move away from `before`. */
function between(before, after) {
  let step = pulls(before).find(({ thing }) => thing === after), found = null;
  for (; step?.link; step = step.from) {
    const { link, thing } = step;
    if (link.after === thing && (!found || link.pull < found.pull)) found = link;
  }
  return found;
}
