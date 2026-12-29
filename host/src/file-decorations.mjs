import { URI } from 'vs/base/common/uri.js';
import { extUri } from 'vs/base/common/resources.js';
import { raceCancellation } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { keyOf, resourceOf } from './texts.mjs';
import { say } from './words.mjs';

// The window names a file by its path, and anything else by its address.
// Rows in views of extensions often stand for things that are no files.
//
// Keep decorations for recently displayed descendants so that collapsing a
// folder does not lose its propagated badge. Never enumerate the disk here.
const CACHE_LIMIT = 4096;
const BATCH = 64;
const clean = (s, limit) => typeof s === 'string' && s.replace(/[\x00-\x1f\x7f]/g, ' ').trim().slice(0, limit) || undefined;

function decoration(data, uri) {
  if (!data) return;
  const [propagate, tooltip, badge, color] = data;
  return { folders: propagate ? around(uri) : [], tooltip: clean(tooltip, 512), badge: clean(badge, 32), color: clean(color?.id, 128) };
}

function around(uri) {
  const folders = [];
  uri = uri.with({ query: '', fragment: '' });
  for (let at = extUri.dirname(uri); !extUri.isEqual(at, uri); uri = at, at = extUri.dirname(at)) folders.push(keyOf(at));
  return folders;
}

function combine(values, child) {
  if (!values.length && !child) return;
  const color = values.find(item => item.color)?.color ?? child?.color;
  // As in VS Code, a folder shows that something inside stands out, and then
  // it does not show its own letters.
  if (child) return { badge: '●', color, tooltip: say('Contains emphasized items'), inside: true };
  const tooltip = [...new Set(values.map(item => item.tooltip).filter(Boolean))].join(' • ').slice(0, 1024);
  const badge = values.map(item => item.badge).filter(Boolean).join(', ').slice(0, 64);
  return { tooltip: tooltip || undefined, badge: badge || undefined, color };
}

const known = path => {
  try { return !!resourceOf(path).scheme; } catch { return false; }
};

export function createFileDecorations({ ext, send, report }) {
  const providers = new Map();
  let watched = new Set(), version = 0, previous, timer;

  function publish() {
    if (timer || !providers.size || !version) return;
    timer = setTimeout(() => {
      timer = undefined;
      if (!providers.size || !version) return;
      const parents = new Map();
      for (const { cache } of providers.values()) {
        for (const data of cache.values()) {
          for (const dir of data?.folders ?? []) {
            if (watched.has(dir) && !parents.has(dir)) parents.set(dir, data);
          }
        }
      }
      const entries = [];
      // The newest provider comes first, as in VS Code.
      const all = [...providers.values()].reverse();
      for (const path of watched) {
        const values = all.map(p => p.cache.get(path)).filter(Boolean);
        const result = combine(values, parents.get(path));
        if (result) entries.push({ path, ...result });
      }
      const serialized = JSON.stringify(entries);
      if (previous !== serialized) send({ type: 'fileDecorations', version, entries });
      previous = serialized;
    }, 10);
  }

  function schedule(provider) {
    if (!provider.running && provider.queue.size) {
      provider.running = true;
      queueMicrotask(() => drain(provider).catch(report));
    }
  }

  async function drain(provider) {
    const { handle, queue, cache } = provider;
    try {
      while (queue.size && providers.get(handle) === provider) {
        const batch = [];
        for (const path of queue) {
          queue.delete(path);
          batch.push(path);
          if (batch.length === BATCH) break;
        }
        const source = new CancellationTokenSource();
        const timeout = setTimeout(() => source.cancel(), 5000);
        const pending = provider.pending = { batch, source };
        try {
          const requests = batch.map((path, id) => ({ id, uri: resourceOf(path) }));
          const result = await raceCancellation(ext.ExtHostDecorations.$provideDecorations(
            handle, requests, source.token), source.token);
          if (provider.pending !== pending || !providers.has(handle)) continue;
          for (const [id, path] of batch.entries()) {
            cache.delete(path);
            cache.set(path, decoration(result?.[id], requests[id].uri));
          }
          if (cache.size > CACHE_LIMIT) {
            for (const path of cache.keys()) {
              if (!watched.has(path)) cache.delete(path);
              if (cache.size <= CACHE_LIMIT) break;
            }
          }
          publish();
        } finally {
          clearTimeout(timeout);
          source.dispose();
          provider.pending = undefined;
        }
      }
    } finally { provider.running = false; }
  }

  function invalidate(provider, paths) {
    const { pending, queue, cache } = provider;
    if (!paths) {
      cache.clear();
      queue.clear();
    }
    if (pending && (!paths || pending.batch.some(p => paths.has(p)))) {
      // Code - OSS returns one object per batch. Retry unaffected rows too.
      provider.pending = undefined;
      pending.source.cancel();
      for (const path of pending.batch) if (watched.has(path)) queue.add(path);
    }
    for (const path of paths ?? watched) {
      if (queue.size >= CACHE_LIMIT && !watched.has(path)) continue;
      queue.add(path);
    }
    schedule(provider);
    if (!paths) publish();
  }

  return {
    service: {
      $registerDecorationProvider(handle) {
        const provider = { handle, cache: new Map(), queue: new Set() };
        providers.set(handle, provider);
        if (providers.size === 1) send({ type: 'fileDecorationProviders', enabled: true });
        invalidate(provider);
      },
      $onDidChange(handle, uris) {
        const provider = providers.get(handle);
        if (!provider) return;
        if (!uris) return invalidate(provider);
        const paths = new Set();
        for (const item of uris) {
          const uri = URI.revive(item);
          const path = keyOf(uri);
          // A provider can notify us of a changed child before its folder
          // has been expanded. Fetch only that URI for possible propagation.
          if (watched.has(path) || provider.cache.has(path) || around(uri).some(dir => watched.has(dir))) paths.add(path);
        }
        invalidate(provider, paths);
      },
      $unregisterDecorationProvider(handle) {
        const provider = providers.get(handle);
        if (!provider) return;
        providers.delete(handle);
        provider.pending?.source.cancel();
        if (providers.size) publish();
        else {
          watched.clear();
          version = 0;
          send({ type: 'fileDecorationProviders', enabled: false });
        }
      },
    },
    observe(event) {
      if (!providers.size || !Number.isSafeInteger(event.version) || event.version <= version) return;
      version = event.version;
      previous = undefined;
      watched = new Set(event.paths.slice(0, 1024).filter(known));
      for (const provider of providers.values()) {
        const { pending, queue, cache } = provider;
        for (const path of queue) if (!watched.has(path)) queue.delete(path);
        for (const path of watched) {
          if (!cache.has(path) && !pending?.batch.includes(path)) queue.add(path);
        }
        schedule(provider);
      }
      publish();
    },
  };
}
