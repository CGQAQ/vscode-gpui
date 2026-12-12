import { randomUUID } from 'node:crypto';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';

const treeMime = id => 'application/vnd.code.tree.' + id.toLowerCase();
const uriList = 'text/uri-list';
const mimes = values => Array.isArray(values)
  ? values.filter(value => typeof value === 'string' && value).map(value => value.toLowerCase()) : [];

export function treeDragOptions(id, options) {
  const enabled = options.hasHandleDrag || options.hasHandleDrop;
  return {
    hasHandleDrag: !!options.hasHandleDrag,
    dragTypes: enabled ? [...new Set([treeMime(id), ...mimes(options.dragMimeTypes)])] : [],
    dropTypes: options.hasHandleDrop ? mimes(options.dropMimeTypes) : [],
  };
}

// GPUI carries only the gesture id and declared types. The upstream extension
// host keeps the original DataTransferItems until the gesture is consumed.
export function treeDrags(api, trees, dispatch) {
  let active, request = 0;
  const pending = new Set();

  function finish(job, cancel) {
    if (!pending.delete(job)) return;
    if (active === job) active = undefined;
    if (cancel) job.cancel.cancel();
    job.cancel.dispose();
    if (job.source.hasHandleDrag) dispatch(api.$releaseDragOperation(job.uuid));
  }

  async function start({ id, version, handle, operation }) {
    if (active) finish(active, true);
    const source = trees.get(id);
    if (!operation || !source?.dragTypes.length || source.version !== version || !source.items.has(handle)) return;
    const job = { source, handle, operation, uuid: randomUUID(), cancel: new CancellationTokenSource() };
    pending.add(job);
    active = job;
    if (!source.hasHandleDrag) return;
    job.transfer = api.$handleDrag(id, [handle], job.uuid, job.cancel.token);
    try { await job.transfer; }
    catch (error) {
      if (!pending.has(job)) return;
      finish(job, true);
      throw error;
    }
  }

  async function drop({ id, version, handle, operation }) {
    const job = active;
    if (!job || job.operation !== operation) return;
    // Claim before awaiting handleDrag. GPUI releases its preview immediately
    // after a drop and the resulting dragEnd must not cancel accepted drops.
    active = undefined;
    const { source, uuid, handle: from } = job;
    const target = job.target = trees.get(id);
    const item = source.items.get(from);
    const offered = new Set(source.dragTypes);
    if (item?.resourceUri) offered.add(uriList);
    const accepts = type => offered.has(type) && target.dropTypes.includes(type);
    if (!item || !target || target.version !== version || (handle != null && !target.items.has(handle))
        || !target.dropTypes.some(type => offered.has(type))) {
      finish(job, true);
      return;
    }
    try {
      const data = await job.transfer;
      if (!pending.has(job)) return;
      const items = new Map();
      const add = (mime, asString) => {
        if (accepts(mime)) items.set(mime, { id: randomUUID(), asString });
      };
      add(treeMime(source.id), JSON.stringify({ id: source.id, itemHandles: [from] }));
      if (item.resourceUri) add(uriList, URI.revive(item.resourceUri).toString());

      // Code - OSS merges the entire cached transfer for a same-tree drop.
      // If any type is undeclared, forward only the filtered DTO instead.
      let restore = source === target && source.hasHandleDrag;
      for (const [mime, dto] of data?.items ?? []) {
        const type = mime.toLowerCase();
        if (accepts(type) && !dto.fileData) items.set(type, dto);
        else restore = false;
      }
      if (!items.size) return;
      job.delivering = true;
      await api.$handleDrop(id, ++request, { items: [...items] }, handle ?? undefined, job.cancel.token,
        uuid, restore ? source.id : undefined, restore ? [from] : undefined);
    } catch (error) {
      // start() reports a failed drag. Disposing a view also cancels a drop.
      if (pending.has(job)) throw error;
    } finally { finish(job, false); }
  }

  return {
    start, drop,
    end(operation) {
      if (active?.operation === operation) finish(active, true);
    },
    invalidate(tree, disposed = false) {
      for (const job of pending) {
        if ((disposed || !job.delivering) && (job.source === tree || job.target === tree)) finish(job, true);
      }
    },
    shutdown() { for (const job of pending) finish(job, true); },
  };
}
