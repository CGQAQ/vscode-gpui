import { randomUUID } from 'node:crypto';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { transferFiles } from './drop-files.mjs';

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
export function treeDrags(api, trees, dispatch, folders) {
  let active, request = 0;
  const pending = new Set();
  const fileDrops = new Map();

  function finish(job, cancel) {
    if (!pending.delete(job)) return;
    if (active === job) active = undefined;
    if (cancel) job.cancel.cancel();
    job.cancel.dispose();
    if (job.request != null) fileDrops.delete(job.request);
    if (job.source?.hasHandleDrag) dispatch(api.$releaseDragOperation(job.uuid));
  }

  async function start({ id, version, handle, operation }) {
    if (active) finish(active, true);
    const source = trees.get(id);
    if (!operation || !source?.dragTypes.length || source.version !== version || !source.items.has(handle)) return;
    // Capture the drag source once, even if selection changes during an
    // asynchronous transfer. A row outside the selection drags by itself.
    const handles = source.selection.includes(handle) ? source.selection : [handle];
    const job = { source, handles, operation, uuid: randomUUID(), cancel: new CancellationTokenSource() };
    pending.add(job);
    active = job;
    if (!source.hasHandleDrag) return;
    job.transfer = api.$handleDrag(id, handles, job.uuid, job.cancel.token);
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
    const { source, uuid, handles } = job;
    const target = job.target = trees.get(id);
    const resources = handles.map(key => source.items.get(key)?.resourceUri).filter(Boolean);
    const offered = new Set(source.dragTypes);
    if (resources.length) offered.add(uriList);
    const accepts = type => offered.has(type) && target.dropTypes.includes(type);
    if (!target || target.version !== version || (handle != null && !target.items.has(handle))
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
      add(treeMime(source.id), JSON.stringify({ id: source.id, itemHandles: handles }));
      if (resources.length) add(uriList, resources.map(uri => URI.revive(uri).toString()).join('\r\n'));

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
        uuid, restore ? source.id : undefined, restore ? handles : undefined);
    } catch (error) {
      // start() reports a failed drag. Disposing a view also cancels a drop.
      if (pending.has(job)) throw error;
    } finally { finish(job, false); }
  }

  // Lists and tabs of the app give only the addresses of their files.
  async function dropFiles({ id, version, handle, paths, inside }) {
    const target = trees.get(id);
    if (!target?.dropTypes.length || target.version !== version || target.renderedRevision !== target.revision
        || (handle != null && !target.items.has(handle))) return;
    const job = { target, request: ++request, cancel: new CancellationTokenSource() };
    pending.add(job);
    try {
      const transfer = await transferFiles(paths, folders);
      if (!transfer || !pending.has(job) || trees.get(id) !== target || target.version !== version) return;
      const items = transfer.data.items.filter(([mime, item]) => inside && item.fileData ? false
        : target.dropTypes.includes(mime) || (item.fileData && target.dropTypes.includes('files')));
      if (!items.length) return;
      job.transfer = transfer;
      job.files = new Set(items.flatMap(([, item]) => item.fileData ? [item.fileData.id] : []));
      job.delivering = true;
      fileDrops.set(job.request, job);
      await api.$handleDrop(id, job.request, { items }, handle ?? undefined, job.cancel.token);
    } catch (error) {
      if (pending.has(job)) throw error;
    } finally { finish(job, false); }
  }

  async function resolveDropFileData(id, requestId, item) {
    const job = fileDrops.get(requestId);
    if (!job || job.target.id !== id || trees.get(id) !== job.target || !job.files.has(item)) {
      throw new Error('Unknown or expired tree drop file');
    }
    const data = await job.transfer.resolve(item);
    if (!pending.has(job)) throw new Error('Tree drop cancelled');
    return data;
  }

  return {
    start, drop, dropFiles, resolveDropFileData,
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
