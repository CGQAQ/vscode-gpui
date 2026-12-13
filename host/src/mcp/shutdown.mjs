// Keep only numeric handles and completion signals after closing an inspection.
// A successful $stopMcp RPC does not acknowledge that the server stopped.
export function trackStops(stop, timeout = 750) {
  const tracked = new Map();
  async function close(id) {
    const item = tracked.get(id);
    if (!item) return true;
    // The first request closes stdin. A second asks the pinned transport to
    // terminate a stuck process or abort a stalled HTTP DELETE.
    for (let attempt = 0; attempt < 2; ++attempt) {
      Promise.resolve().then(() => stop(id)).catch(() => {});
      let timer;
      const limit = new Promise(resolve => { timer = setTimeout(resolve, timeout, false); });
      try { if (await Promise.race([item.promise, limit])) return true; }
      finally { clearTimeout(timer); }
    }
    item.unconfirmed = true;
    return false;
  }
  return {
    track(id) { tracked.set(id, Promise.withResolvers()); },
    confirm(id) {
      tracked.get(id)?.resolve(true);
      tracked.delete(id);
    },
    close,
    get unconfirmed() { return [...tracked.keys()].filter(id => tracked.get(id).unconfirmed); },
  };
}
