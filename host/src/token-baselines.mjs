// What providers of semantic tokens have sent last for each file, so that a
// provider that can do it only sends what is different.
const most = 40;

/** Puts the changes into the numbers. Returns nothing if they don't fit. */
export function changeTokens(data, edits) {
  const parts = [];
  let at = 0;
  // They come in the order of their places.
  for (const { start, deleteCount, data: added } of edits) {
    if (start < at || start > data.length) return;
    parts.push(data.subarray(at, start), added ?? []);
    at = Math.min(start + deleteCount, data.length);
  }
  parts.push(data.subarray(at));
  const result = new Uint32Array(parts.reduce((length, part) => length + part.length, 0));
  let end = 0;
  for (const part of parts) {
    result.set(part, end);
    end += part.length;
  }
  return result;
}

export function tokenBaselines(release) {
  const all = new Map();
  const drop = key => {
    const old = all.get(key);
    if (all.delete(key)) release(old.handle, old.id);
  };
  return {
    /** The host forgets a result when someone asks for its changes, so it counts once. */
    take(handle, path) {
      const key = handle + ' ' + path, last = all.get(key);
      all.delete(key);
      return last;
    },
    keep(handle, path, id, data) {
      const key = handle + ' ' + path;
      drop(key);
      all.set(key, { handle, id, data });
      if (all.size > most) drop(all.keys().next().value);
    },
    /** The results of a provider end with it. */
    forget(handle) {
      for (const [key, last] of all) if (last.handle === handle) all.delete(key);
    },
  };
}
