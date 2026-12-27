import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { EditPositions } from './text-edits.mjs';
import { documentSettings } from './settings.mjs';
import { resourceOf } from './texts.mjs';

const maxLenses = 500;
const resolveConcurrency = 8;

function label(value, limit) {
  if (typeof value !== 'string') return '';
  return value.slice(0, limit).replace(/[\u0000-\u001f\u007f-\u009f\u2028\u2029]/g, ' ').toWellFormed().trim();
}

function validRange(positions, range) {
  if (!range) return false;
  try {
    return positions.offset(range.startLineNumber, range.startColumn) <=
      positions.offset(range.endLineNumber, range.endColumn);
  } catch { return false; }
}

export function createCodeLenses({ ext, docs, activate, providers, send, configuration, execute }) {
  const features = ext.ExtHostLanguageFeatures;
  const registry = new Map();
  const events = new Map();
  const sessions = new Map();

  function enabled(doc, compared) {
    // Comparisons have a setting of their own, and ask only if it is on.
    return compared || documentSettings(configuration, doc).getValue('editor.codeLens') !== false;
  }

  function fresh(doc) {
    const current = docs.get(doc.path);
    return current?.version === doc.version && current.languageId === doc.languageId && current.text === doc.text;
  }

  function release(lists) {
    for (const [handle, id] of lists) features.$releaseCodeLenses(handle, id).catch(console.warn);
    lists.length = 0;
  }

  function stop(path) {
    const state = sessions.get(path);
    if (!state) return;
    sessions.delete(path);
    state.source.dispose(true);
    // Commands with arguments are opaque handles into the provider's cache.
    // A command may itself change the document and invalidate this session.
    if (!state.running) release(state.lists);
  }

  function cancel() {
    for (const path of sessions.keys()) stop(path);
  }

  function refresh() {
    cancel();
    send({ type: 'refreshCodeLenses', enabled: registry.size > 0 });
  }

  async function query(doc, token, lists, resolveCount, native = false) {
    await activate('onLanguage:' + doc.languageId);
    if (token.isCancellationRequested || !fresh(doc)) return [];
    const uri = resourceOf(doc.path);
    const handles = providers(registry, doc);
    if (!handles.length) return [];
    const positions = native && new EditPositions(doc.text);
    const groups = await Promise.all(handles.map(async (handle, rank) => {
      try {
        const result = await features.$provideCodeLenses(handle, uri, token);
        if (result?.cacheId != null) {
          if (token.isCancellationRequested) release([[handle, result.cacheId]]);
          else lists.push([handle, result.cacheId]);
        }
        if (!token.isCancellationRequested && Array.isArray(result?.lenses)) {
          return result.lenses.filter(lens => !native || validRange(positions, lens.range))
            .map(lens => ({ lens, rank, handle }));
        }
      } catch (error) {
        if (!token.isCancellationRequested) console.warn(error);
      }
      return [];
    }));
    if (token.isCancellationRequested || !fresh(doc)) return [];
    const entries = groups.flat().filter(entry => registry.has(entry.handle)).sort((a, b) =>
      a.lens.range.startLineNumber - b.lens.range.startLineNumber || a.rank - b.rank ||
      a.lens.range.startColumn - b.lens.range.startColumn);
    if (native && entries.length > maxLenses) entries.length = maxLenses;
    // Omitting itemResolveCount returns even unresolved lenses. With a count,
    // include all eager commands plus the requested number of lazy lenses.
    if (resolveCount == null) return entries.map(entry => entry.lens);
    const lazy = entries.filter(entry => !entry.lens.command && resolveCount-- > 0);
    // The API collects eager commands before awaiting resolution. In the
    // editor each lens must instead keep its original position in the row.
    const selected = native ? entries : entries.filter(entry => entry.lens.command);
    let next = 0;
    async function worker() {
      while (next < lazy.length && !token.isCancellationRequested && fresh(doc)) {
        const entry = lazy[next++];
        if (!registry.has(entry.handle)) continue;
        try {
          entry.lens = await features.$resolveCodeLens(entry.handle, entry.lens, token) ?? entry.lens;
        } catch (error) {
          if (!token.isCancellationRequested) console.warn(error);
        }
        if (!native) selected.push(entry);
      }
    }
    await Promise.all(Array.from({ length: Math.min(resolveConcurrency, lazy.length) }, worker));
    if (token.isCancellationRequested || !fresh(doc)) return [];
    return selected.filter(entry => registry.has(entry.handle)).map(entry => entry.lens);
  }

  async function request({ session, path, version, compared }) {
    const doc = docs.get(path);
    const reply = { type: 'codeLenses', session, path, version, items: [] };
    if (!doc || doc.version !== version) return send(reply);
    stop(path);
    if (!enabled(doc, compared)) return send(reply);
    const state = { session, doc, source: new CancellationTokenSource(), lists: [], commands: [], running: 0 };
    sessions.set(path, state);
    try {
      const lenses = await query(doc, state.source.token, state.lists, maxLenses, true);
      if (sessions.get(path) !== state) return;
      for (const { range, command } of lenses) {
        const title = label(command?.title, 256);
        if (!title) continue;
        const tooltip = label(command.tooltip, 1024) || undefined;
        // Without a command it only says something.
        const plain = typeof command.id !== 'string' || !command.id.trim() || undefined;
        reply.items.push({ line: range.startLineNumber - 1, title, tooltip, plain });
        state.commands.push(command);
      }
    } finally {
      if (sessions.get(path) === state) {
        if (!state.commands.length) stop(path);
        send(reply);
      }
    }
  }

  async function run({ session, index }) {
    if (!Number.isInteger(index) || index < 0) return;
    for (const [path, state] of sessions) {
      if (state.session !== session) continue;
      const command = state.commands[index];
      if (!command?.id || !fresh(state.doc)) return;
      state.running++;
      try {
        await execute(command.id, command.arguments);
      } finally {
        state.running--;
        if (!state.running && sessions.get(path) !== state) release(state.lists);
      }
      return;
    }
  }

  return {
    services: {
      $registerCodeLensSupport(handle, selector, eventHandle) {
        registry.set(handle, selector);
        if (eventHandle != null) events.set(eventHandle, handle);
        send({ type: 'refreshCodeLenses', enabled: true });
      },
      $emitCodeLensEvent(eventHandle) {
        if (events.has(eventHandle)) refresh();
      },
    },
    unregister(handle) {
      if (!registry.delete(handle)) return;
      for (const [event, owner] of events) if (owner === handle) events.delete(event);
      refresh();
    },
    request, cancel, refresh, run,
    dismiss({ session }) {
      for (const [path, state] of sessions) if (state.session === session) stop(path);
    },
    invalidate() {
      for (const [path, state] of sessions) if (!fresh(state.doc)) stop(path);
    },
    async execute(resource, resolveCount) {
      const uri = URI.revive(resource);
      const doc = docs.at(uri);
      if (!doc) return [];
      const lists = [];
      try {
        return await query(doc, CancellationToken.None, lists, resolveCount);
      } finally {
        // The upstream API converter must recover the original arguments first.
        if (lists.length) setTimeout(release, 100, lists).unref();
      }
    },
  };
}
