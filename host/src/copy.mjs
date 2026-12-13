// Only the last editor copy owns prepared items. Native clipboard text stays
// portable; extension objects and MIME data never leave this host.
import { createHash } from 'node:crypto';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { raceTimeout } from 'vs/base/common/async.js';
import { matchesMimeType } from 'vs/base/common/dataTransfer.js';

const digest = text => createHash('sha256').update(text).digest('hex');
export function createCopy(api) {
  let last;
  function clear() {
    for (const task of last?.tasks ?? []) task.source.dispose(true);
    last = undefined;
  }

  function prepare({ copyId, text }, uri, ranges, providers) {
    clear();
    if (!copyId || !text || !ranges.length || !providers.length) return;
    const tasks = providers.map(([handle, metadata]) => {
      const source = new CancellationTokenSource();
      // The upstream adapter caches the original DataTransferItem by id. Keep
      // that id intact when another provider also contributes this MIME type.
      const promise = raceTimeout(
        api.$prepareDocumentPaste(handle, uri, ranges, { items: [] }, source.token).catch(() => undefined),
        2000, () => source.cancel(),
      );
      return { handle, source, promise, types: metadata.copyMimeTypes ?? [] };
    });
    last = { copyId, digest: digest(text), tasks };
  }

  async function merge({ copyId, text }, data, types) {
    const copy = last;
    if (!copy || copy.copyId !== copyId || copy.digest !== digest(text)) return;
    const matching = copy.tasks.filter(task => types.some(type => matchesMimeType(type, task.types)));
    const results = await Promise.all(matching.map(task => task.promise));
    if (copy !== last) return;
    const items = new Map(data.items);
    for (let index = matching.length - 1; index >= 0; index--) {
      const task = matching[index];
      if (!copy.tasks.includes(task)) continue;
      for (const [mime, entry] of results[index]?.items ?? []) {
        if (typeof mime === 'string' && entry?.id) items.set(mime.toLowerCase(), entry);
      }
    }
    data.items = [...items];
  }

  function unregister(handle) {
    const task = last?.tasks.find(task => task.handle === handle);
    if (!task) return;
    task.source.dispose(true);
    last.tasks = last.tasks.filter(t => t !== task);
    if (!last.tasks.length) clear();
  }

  return { prepare, merge, unregister, clear };
}
