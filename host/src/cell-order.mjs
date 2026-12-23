// How to tell extensions that the cells of a notebook are in another order.

/** Ranges of the old list that go away, with what comes in their place. */
export function splices(before, after) {
  const stays = new Set(after), known = new Set(before);
  const changes = [];
  let from = 0, to = 0;
  while (from < before.length || to < after.length) {
    if (from < before.length && before[from] === after[to]) {
      from++;
      to++;
      continue;
    }
    const change = [from, 0, []];
    while (from < before.length && !stays.has(before[from])) {
      from++;
      change[1]++;
    }
    while (to < after.length && !known.has(after[to])) change[2].push(after[to++]);
    if (!change[1] && !change[2].length) throw new Error('Cells cannot move and change at once');
    changes.push(change);
  }
  return changes;
}

/** Single moves, each in the list that the one before leaves. */
export function moves(before, after) {
  const cells = [...before];
  const found = [];
  for (const [newIdx, cell] of after.entries()) {
    const index = cells.indexOf(cell, newIdx);
    if (index === newIdx) continue;
    cells.splice(newIdx, 0, ...cells.splice(index, 1));
    found.push({ index, length: 1, newIdx });
  }
  return found;
}
