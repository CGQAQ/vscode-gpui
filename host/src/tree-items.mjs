// The items of a tree as its extension gave them. They stay until the
// extension says that they changed, so opening a row again asks for nothing.

const top = '';

export function treeItems(tree, { fetch, checked, failed, busy }) {
  // The children of an item by its handle, and those that are on their way.
  const children = new Map(), coming = new Map();
  const known = new Map();

  /** Forgets what is inside of an item. */
  function drop(key) {
    coming.delete(key);
    const items = children.get(key);
    children.delete(key);
    for (const { handle } of items ?? []) {
      if (children.has(handle) || coming.has(handle)) drop(handle);
      known.delete(handle);
    }
  }
  function clear() {
    for (const map of [children, coming, known]) map.clear();
  }

  /** A box that is checked checks new ones inside of it. */
  function inherit(item, items) {
    if (tree.manual || !item?.checkbox?.isChecked) return;
    const more = items.filter(child => child.checkbox?.isChecked === false);
    for (const child of more) child.checkbox.isChecked = true;
    if (more.length) checked(more);
  }

  async function ask(key, item) {
    const done = busy();
    try { return (await fetch(item && [key]))?.[0]?.slice(1) ?? []; }
    catch (error) {
      // A tree can go away while it is asked.
      if (error?.name !== 'NoTreeViewError') failed(error);
      return [];
    } finally { done(); }
  }

  /** What is inside of an item, or the first rows without one. */
  function inside(item) {
    const key = item?.handle ?? top;
    if (children.has(key)) return children.get(key);
    if (coming.has(key)) return coming.get(key);
    const job = ask(key, item).then(items => {
      // Somebody forgot them meanwhile.
      if (coming.get(key) !== job) return coming.get(key) ?? children.get(key) ?? items;
      coming.delete(key);
      children.set(key, items);
      for (const child of items) known.set(child.handle, child);
      inherit(item, items);
      return items;
    });
    coming.set(key, job);
    return job;
  }

  /** Boxes follow each other, unless the extension looks after them. */
  function follow(items) {
    if (tree.manual) return items;
    const more = [];
    const below = item => {
      for (const child of children.get(item.handle) ?? []) {
        if (!child.checkbox || child.checkbox.isChecked === item.checkbox.isChecked) continue;
        child.checkbox.isChecked = item.checkbox.isChecked;
        more.push(child);
        below(child);
      }
    };
    for (const item of items) {
      if (!item.checkbox) continue;
      below(item);
      const seen = new Set();
      for (let parent = known.get(item.parentHandle); parent?.checkbox && !seen.has(parent); parent = known.get(parent.parentHandle)) {
        seen.add(parent);
        const states = new Set((children.get(parent.handle) ?? []).flatMap(({ checkbox }) => checkbox ? [checkbox.isChecked] : []));
        const all = !states.has(false);
        if (!states.size || parent.checkbox.isChecked === all) break;
        parent.checkbox.isChecked = all;
        more.push(parent);
      }
    }
    return [...items, ...more];
  }

  /** Takes over changed items. What is inside of them is asked for again. */
  function refresh(byHandle = {}) {
    const stale = new Set(), boxes = [];
    for (const [handle, item] of Object.entries(byHandle)) {
      const old = known.get(handle);
      if (!old) continue;
      if (old.checkbox?.isChecked !== item.checkbox?.isChecked) boxes.push(old);
      // Its new name is only known to the item above it.
      if (item.handle !== handle) {
        if (known.has(item.parentHandle)) stale.add(item.parentHandle);
        continue;
      }
      for (const key of Object.keys(old)) delete old[key];
      Object.assign(old, item);
      stale.add(handle);
    }
    if (!stale.size) return clear();
    for (const handle of stale) drop(handle);
    follow(boxes);
  }

  /** An item and all items in it that were open before. */
  function seen(item) {
    const inner = (children.get(item.handle) ?? []).filter(({ handle }) => children.has(handle));
    return [item, ...inner.flatMap(seen)];
  }

  return { inside, seen, follow, refresh, clear, get isEmpty() { return !known.size; } };
}
