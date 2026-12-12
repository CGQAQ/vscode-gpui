import { basename } from 'node:path';
import { CancellationToken } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { EditPositions } from './text-edits.mjs';

const none = CancellationToken.None;
const showCalls = 'editor.showCallHierarchy';
const showTypes = 'editor.showTypeHierarchy';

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

  async function start(handle, doc, pos) {
    const roots = await features['$prepare' + name + 'Hierarchy'](handle, URI.file(doc.path), pos, none);
    if (!roots?.length || !registry.has(handle)) return [];
    const raw = roots[0]._sessionId;
    const id = handle + ':' + raw;
    sessions.set(id, { id, raw, handle, busy: 0 });
    if (sessions.size > 10) release(sessions.values().next().value);
    return roots.map(item => ({ ...item, _sessionId: id }));
  }

  async function children(step, item) {
    const session = sessions.get(item?._sessionId);
    if (!session) return [];
    const { id, raw, handle } = session;
    session.busy++;
    try {
      const result = await features[step.rpc](handle, raw, item._itemId, none);
      if (!result || !sessions.has(id)) return [];
      const qualify = child => ({ ...child, _sessionId: id });
      return result.map(edge => step.field
        ? { ...edge, [step.field]: qualify(edge[step.field]) }
        : qualify(edge));
    } catch (error) {
      console.warn(error);
      return [];
    } finally {
      session.busy--;
      if (!session.busy && !sessions.has(id)) release(session);
    }
  }

  return {
    prepare, steps, start, children, registry,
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

function label(text, limit = 512) {
  return text.slice(0, limit).toWellFormed().replace(/[\u0000-\u001f\u007f-\u009f\u2028\u2029]/g, ' ');
}

function describe(item) {
  const path = URI.revive(item.uri).path;
  const location = label(basename(path), 256) + ':' + item.selectionRange.startLineNumber;
  return { label: label(item.name), description: [label(item.detail ?? '', 256), location].filter(Boolean).join(' · ') };
}

export function createHierarchies(context) {
  const { ext, docs, activate, providers, active, open, send, request } = context;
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

  async function prepare(kind, doc, pos) {
    const [handle] = providers(kind.registry, doc);
    if (handle === undefined) return [];
    const roots = await kind.start(handle, doc, pos);
    if (!roots.length || fresh(doc)) return roots;
    kind.finish(roots[0]);
    return [];
  }

  async function pick(title, placeholder, items) {
    const response = await request({
      type: 'pick', title, placeholder, items: items.map((item, handle) => ({ ...item, handle })),
    });
    if (response.ok && Number.isInteger(response.value)) return response.value;
  }

  async function show(kind, doc, invocation) {
    const title = kind === calls ? 'Call Hierarchy' : 'Type Hierarchy';
    const { line = 0, character = 0 } = doc.activePosition ?? {};
    const current = () => {
      const caret = docs.get(doc.path)?.activePosition;
      return latest === invocation && active() === doc.path && fresh(doc)
        && (caret?.line ?? 0) === line && (caret?.character ?? 0) === character;
    };
    const roots = await prepare(kind, doc, { lineNumber: line + 1, column: character + 1 });
    if (!roots.length) {
      if (current()) send({ type: 'message', level: 'info', text: 'No hierarchy available at this position.' });
      return;
    }
    try {
      if (!current()) return;
      const root = roots.length === 1 ? roots[0] : roots[await pick(title, 'Choose a symbol', roots.slice(0, 2000).map(describe))];
      if (!root || !current()) return;
      const steps = [...kind.steps.values()];
      const name = label(root.name);
      const step = steps[await pick(title, name, steps.map(({ label }) => ({ label })))];
      if (!step || !current()) return;
      const result = await kind.children(step, root);
      if (!current()) return;
      const targets = result.map(edge => step.field ? edge[step.field] : edge)
        .filter(item => item.uri.scheme === 'file').slice(0, 2000);
      if (!targets.length) {
        return send({ type: 'message', level: 'info', text: 'No local ' + step.label.toLowerCase() + ' found.' });
      }
      const target = targets[await pick(step.label, name, targets.map(describe))];
      if (!target || !current()) return;
      const path = await open(target.uri, true);
      const positions = new EditPositions(docs.get(path).text);
      const { startLineNumber, startColumn, endLineNumber, endColumn } = target.selectionRange;
      if (positions.offset(startLineNumber, startColumn) > positions.offset(endLineNumber, endColumn)) return;
      send({
        type: 'selection', path,
        anchor: { line: startLineNumber - 1, character: startColumn - 1 },
        activePosition: { line: endLineNumber - 1, character: endColumn - 1 },
      });
    } finally {
      kind.finish(roots[0]);
    }
  }

  return {
    services: {
      $registerCallHierarchyProvider(handle, selector) { calls.registry.set(handle, selector); },
      $registerTypeHierarchyProvider(handle, selector) { types.registry.set(handle, selector); },
    },
    unregister(handle) {
      calls.unregister(handle);
      types.unregister(handle);
    },
    api: new Set([showCalls, showTypes,
      calls.prepare, ...calls.steps.keys(), types.prepare, ...types.steps.keys()]),
    async execute(id, resource, pos) {
      for (const kind of [calls, types]) {
        if (kind.steps.has(id)) return kind.children(kind.steps.get(id), resource);
      }
      const native = id === showCalls || id === showTypes;
      const invocation = native ? ++latest : undefined;
      const path = native ? active() : await open(resource, false, { background: !!active() });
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
