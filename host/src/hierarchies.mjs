import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { displaySymbol } from './workspace-symbols.mjs';
import { resourceOf } from './texts.mjs';

const none = CancellationToken.None;
const showCalls = 'editor.showCallHierarchy';
const showTypes = 'editor.showTypeHierarchy';

export const hierarchyCommands = [
  showCalls, showTypes, 'editor.showIncomingCalls', 'editor.showOutgoingCalls',
  'editor.showSupertypes', 'editor.showSubtypes', 'editor.refocusCallHierarchy',
  'editor.refocusTypeHierarchy', 'editor.closeCallHierarchy', 'editor.closeTypeHierarchy',
];

// The extension host keeps the original provider items, including any private
// fields. Its session IDs are local to each provider, so qualify them before
// returning items to callers. Child requests can then span files and languages
// without looking up a different provider or opening any additional editors.
function hierarchy(features, name, directions) {
  const registry = new Map();
  const sessions = new Map();
  const prepare = '_executePrepare' + name + 'Hierarchy';
  const steps = new Map(directions.map(([label, method, field]) => [
    '_executeProvide' + method, { label, rpc: '$provide' + name + 'Hierarchy' + method, field },
  ]));

  function release(session) {
    sessions.delete(session.id);
    // An outstanding request still needs its cached items until the extension
    // has finished constructing the result. Unregistration removes the entire
    // adapter, and with it all of this provider's items.
    if (!session.busy && registry.has(session.handle)) {
      features['$release' + name + 'Hierarchy'](session.handle, session.raw).catch(console.warn);
    }
  }

  async function start(handle, doc, pos, token = none) {
    const roots = await features['$prepare' + name + 'Hierarchy'](handle, resourceOf(doc.path), pos, token);
    if (!roots?.length || !registry.has(handle)) return [];
    const raw = roots[0]._sessionId;
    const id = handle + ':' + raw;
    // The visible hierarchy owns one pinned session in addition to the
    // bounded public API cache, even when extensions run their own queries.
    const pinned = token !== none;
    sessions.set(id, { id, raw, handle, busy: 0, pinned });
    if (sessions.size > 10) {
      const api = [...sessions.values()].filter(entry => !entry.pinned);
      if (api.length > 10) release(api[0]);
    }
    return roots.map(item => ({ ...item, _sessionId: id }));
  }

  async function children(step, item, token = none) {
    const session = sessions.get(item?._sessionId);
    if (!session) return [];
    const { id, raw, handle } = session;
    session.busy++;
    try {
      const result = await features[step.rpc](handle, raw, item._itemId, token);
      if (!result || !sessions.has(id)) return [];
      const qualify = child => ({ ...child, _sessionId: id });
      return result.map(edge => step.field
        ? { ...edge, [step.field]: qualify(edge[step.field]) }
        : qualify(edge));
    } catch (error) {
      if (!token.isCancellationRequested) console.warn(error);
      return [];
    } finally {
      session.busy--;
      if (!session.busy && !sessions.has(id)) release(session);
    }
  }

  return {
    prepare, steps, start, children, registry,
    owns(handle, item) {
      return sessions.get(item._sessionId)?.handle === handle;
    },
    finish(item) {
      const session = sessions.get(item._sessionId);
      if (session) release(session);
    },
    unregister(handle) {
      if (!registry.delete(handle)) return;
      for (const session of sessions.values()) if (session.handle === handle) release(session);
    },
  };
}

// Keep opaque, provider-owned identity here. Only validated local symbol
// locations and row numbers cross the native workbench boundary.
function rows(items) {
  const result = [];
  for (const item of items) {
    if (!item) continue;
    const display = displaySymbol({
      name: item.name, kind: item.kind, containerName: item.detail,
      location: { uri: item.uri, range: item.selectionRange },
    });
    if (display) result.push({ item, display });
    if (result.length === 2000) break;
  }
  return result;
}

export function createHierarchies(context) {
  const { ext, docs, activate, providers, active, readDocument, send, changed } = context;
  let view, pending;
  let latest = 0;
  const calls = hierarchy(ext.ExtHostLanguageFeatures, 'Call', [
    ['Incoming Calls', 'IncomingCalls', 'from'], ['Outgoing Calls', 'OutgoingCalls', 'to'],
  ]);
  const types = hierarchy(ext.ExtHostLanguageFeatures, 'Type', [
    ['Supertypes', 'Supertypes'], ['Subtypes', 'Subtypes'],
  ]);
  const fresh = doc => {
    const next = docs.get(doc.path);
    return next?.version === doc.version && next.languageId === doc.languageId && next.text === doc.text;
  };

  async function prepare(kind, doc, pos, token) {
    const [handle] = providers(kind.registry, doc);
    if (handle === undefined) return [];
    const roots = await kind.start(handle, doc, pos, token);
    if (!roots.length || fresh(doc)) return roots;
    kind.finish(roots[0]);
    return [];
  }

  function dismiss() {
    pending?.dispose(true);
    pending = undefined;
    const state = view;
    if (!state) return;
    view = undefined;
    state.source.dispose(true);
    state.kind.finish(state.first);
    send({ type: 'hierarchyClosed', session: state.session });
  }

  function publish(state, loading) {
    const { session, root, items, reverse, history, kind } = state;
    send({
      type: 'hierarchy', session, revision: ++state.revision,
      calls: kind === calls, loading, reverse, back: !!history.length,
      root: root?.display, items: items.map(row => row.display),
    });
  }

  async function load(state) {
    if (!state.root) {
      state.items = state.roots;
      return publish(state, false);
    }
    state.items = [];
    publish(state, true);
    const step = [...state.kind.steps.values()][Number(state.reverse)];
    const { token } = state.source;
    const result = await state.kind.children(step, state.root.item, token);
    if (token.isCancellationRequested || state !== view) return;
    state.items = rows(result.map(edge => step.field ? edge[step.field] : edge));
    publish(state, false);
  }

  async function browse({ session, revision, op, reverse, index }) {
    const state = view;
    if (!state || state.session !== session) return;
    if (op === 'close') return dismiss();
    // A double click may be delivered after the first drill has populated an
    // entirely different page. Row numbers only belong to a single revision.
    if (state.revision !== revision) return;
    if (op === 'drill' && Number.isInteger(index) && state.items[index]) {
      state.history.push({ root: state.root, reverse: state.reverse });
      if (state.history.length > 64) state.history.shift();
      state.root = state.items[index];
    } else if (op === 'back' && state.history.length) {
      Object.assign(state, state.history.pop());
    } else if (op === 'direction' && typeof reverse === 'boolean' && state.reverse !== reverse) {
      state.reverse = reverse;
    } else return;
    state.source.dispose(true);
    state.source = new CancellationTokenSource();
    await load(state);
  }

  async function show(kind, doc, invocation) {
    const { line = 0, character = 0 } = doc.activePosition ?? {};
    if (latest !== invocation) return;
    const source = pending = new CancellationTokenSource();
    const { token } = source;
    let roots;
    try {
      roots = await prepare(kind, doc, { lineNumber: line + 1, column: character + 1 }, token);
    } catch (error) {
      if (token.isCancellationRequested) return;
      source.dispose();
      throw error;
    } finally {
      if (pending === source) pending = undefined;
    }
    const caret = docs.get(doc.path)?.activePosition;
    const current = !token.isCancellationRequested && latest === invocation && active() === doc.path && fresh(doc)
      && (caret?.line ?? 0) === line && (caret?.character ?? 0) === character;
    const entries = rows(roots);
    if (!current || !entries.length) {
      source.dispose(true);
      if (roots.length) kind.finish(roots[0]);
      if (current) send({ type: 'message', level: 'info', text: 'No local hierarchy available at this position.' });
      return;
    }
    const state = view = {
      kind, source, first: roots[0], roots: entries, session: invocation, revision: 0,
      root: entries.length === 1 ? entries[0] : undefined, history: [], reverse: false,
    };
    await load(state);
  }

  return {
    browse, dismiss,
    services: {
      $registerCallHierarchyProvider(handle, selector) {
        calls.registry.set(handle, selector);
        changed();
      },
      $registerTypeHierarchyProvider(handle, selector) {
        types.registry.set(handle, selector);
        changed();
      },
    },
    contexts: doc => ({
      editorHasCallHierarchyProvider: !!doc && providers(calls.registry, doc).length > 0,
      editorHasTypeHierarchyProvider: !!doc && providers(types.registry, doc).length > 0,
    }),
    unregister(handle) {
      const current = view?.kind.owns(handle, view.first);
      calls.unregister(handle);
      types.unregister(handle);
      if (current) dismiss();
    },
    api: new Set([...hierarchyCommands,
      calls.prepare, ...calls.steps.keys(), types.prepare, ...types.steps.keys()]),
    async execute(id, resource, pos) {
      for (const kind of [calls, types]) {
        if (kind.steps.has(id)) return kind.children(kind.steps.get(id), resource);
      }
      const native = id === showCalls || id === showTypes;
      if (!native && hierarchyCommands.includes(id)) return send({ type: 'hierarchyCommand', id });
      const invocation = native ? ++latest : undefined;
      if (native) dismiss();
      const path = native ? active() : await readDocument(resource);
      const doc = docs.get(path);
      if (!doc) {
        if (native) return send({ type: 'message', level: 'info', text: 'Open a saved text file first.' });
        return [];
      }
      await Promise.all([activate('onLanguage:' + doc.languageId), activate('onLanguage')]);
      if (!fresh(doc)) return [];
      if (native) return show(id === showCalls ? calls : types, doc, invocation);
      const roots = await prepare(id === calls.prepare ? calls : types, doc, pos);
      // Code - OSS exposes only the first call root and all type roots.
      return id === calls.prepare ? roots.slice(0, 1) : roots;
    },
  };
}
