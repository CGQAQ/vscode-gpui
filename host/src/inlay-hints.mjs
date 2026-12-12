import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { Range } from 'vs/editor/common/core/range.js';
import { Position } from 'vs/editor/common/core/position.js';
import { InlayHintKind } from 'vs/editor/common/languages.js';
import { EditPositions } from './text-edits.mjs';

const maxHints = 2000;
const maxLabel = 256;

// Native labels are read-only text. Leave the full label parts, commands,
// tooltips and text edits intact for the public extension command.
function nativeLabel(label) {
  let text = '';
  if (typeof label === 'string') {
    text = label.slice(0, maxLabel);
  } else if (Array.isArray(label)) {
    for (const part of label) {
      if (typeof part?.label === 'string') text += part.label.slice(0, maxLabel - text.length);
      if (text.length === maxLabel) break;
    }
  }
  return text.replace(/[\u0000-\u001f\u007f-\u009f\u2028\u2029]/g, ' ').toWellFormed();
}

function nativeItems(hints, positions) {
  const items = [];
  for (const hint of hints) {
    if (items.length === maxHints) break;
    const { lineNumber, column } = hint.position;
    try {
      positions.offset(lineNumber, column);
    } catch { continue; } // Never split a UTF-16 surrogate in the native editor.
    const label = nativeLabel(hint.label);
    if (!label.trim()) continue;
    const item = { position: { line: lineNumber - 1, character: column - 1 }, label };
    if (hint.kind === InlayHintKind.Type || hint.kind === InlayHintKind.Parameter) item.kind = hint.kind;
    if (typeof hint.paddingLeft === 'boolean') item.paddingLeft = hint.paddingLeft;
    if (typeof hint.paddingRight === 'boolean') item.paddingRight = hint.paddingRight;
    items.push(item);
  }
  return items;
}

export function createInlayHints({ ext, docs, activate, providers, send, configuration }) {
  const features = ext.ExtHostLanguageFeatures;
  const registry = new Map();
  const events = new Map();
  // A split view can keep two documents visible and requesting hints
  // independently. Changing the active editor or caret does not invalidate them.
  const pending = new Map();

  function enabled(language) {
    const { defaults, userLocal, workspace } = configuration;
    const value = defaults.merge(userLocal, workspace).override(language).getValue('editor.inlayHints.enabled');
    return value !== false && value !== 'off' && value !== 'offUnlessPressed';
  }

  function fresh(doc) {
    const current = docs.get(doc.path);
    return current?.version === doc.version && current.languageId === doc.languageId && current.text === doc.text;
  }

  function stop(path) {
    const state = pending.get(path);
    pending.delete(path);
    state?.source.dispose(true);
  }

  function cancel() {
    for (const path of pending.keys()) stop(path);
  }

  function refresh() {
    cancel();
    send({ type: 'refreshInlayHints', enabled: registry.size > 0 });
  }

  async function query(doc, range, token, positions) {
    await activate('onLanguage:' + doc.languageId);
    if (token.isCancellationRequested || !fresh(doc)) return [];
    const handles = providers(registry, doc);
    if (!handles.length) return [];
    // The line index is lazy. Avoid indexing the entire buffer for editors
    // with no matching hint providers.
    if (positions) {
      try {
        positions.offset(range.startLineNumber, range.startColumn);
        positions.offset(range.endLineNumber, range.endColumn);
      } catch { return []; }
    }
    const uri = URI.file(doc.path);
    const caches = [];
    const release = () => {
      for (const [handle, id] of caches) features.$releaseInlayHints(handle, id).catch(console.warn);
    };
    try {
      const lists = await Promise.all(handles.map(async handle => {
        try {
          const result = await features.$provideInlayHints(handle, uri, range, token);
          if (result?.cacheId != null) {
            if (positions) features.$releaseInlayHints(handle, result.cacheId).catch(console.warn);
            else caches.push([handle, result.cacheId]);
          }
          if (registry.has(handle) && Array.isArray(result?.hints)) return result.hints;
        } catch (error) {
          if (!token.isCancellationRequested) console.warn(error);
        }
        return [];
      }));
      if (token.isCancellationRequested || !fresh(doc)) return [];
      return lists.flat().filter(hint => hint?.position && range.containsPosition(hint.position))
        .sort((a, b) => Position.compare(a.position, b.position));
    } finally {
      // extHostApiCommands must recover cached command arguments before
      // the lists owning them are released. Native results have no commands.
      if (caches.length) setTimeout(release, 0).unref();
    }
  }

  async function request({ session, path, version, start, end }) {
    const doc = docs.get(path);
    const reply = { type: 'inlayHints', session, path, version, items: [] };
    if (!doc || doc.version !== version) return send(reply);
    stop(path);
    if (!enabled(doc.languageId) || !start || !end || start.line > end.line ||
        (start.line === end.line && start.character > end.character)) return send(reply);
    const positions = new EditPositions(doc.text);
    const range = new Range(start.line + 1, start.character + 1, end.line + 1, end.character + 1);
    const state = { session, doc, source: new CancellationTokenSource() };
    pending.set(path, state);
    try {
      const hints = await query(doc, range, state.source.token, positions);
      if (pending.get(path) === state) reply.items = nativeItems(hints, positions);
    } finally {
      if (pending.get(path) === state) {
        pending.delete(path);
        state.source.dispose();
        send(reply);
      }
    }
  }

  return {
    services: {
      $registerInlayHintsProvider(handle, selector, _supportsResolve, eventHandle) {
        registry.set(handle, selector);
        if (eventHandle != null) events.set(eventHandle, handle);
        // Registration can itself be the result of activating a pending query.
        send({ type: 'refreshInlayHints', enabled: registry.size > 0 });
      },
      $emitInlayHintsEvent(eventHandle) {
        if (events.has(eventHandle)) refresh();
      },
    },
    unregister(handle) {
      if (!registry.delete(handle)) return;
      for (const [event, owner] of events) if (owner === handle) events.delete(event);
      refresh();
    },
    request, cancel, refresh,
    dismiss({ session }) {
      for (const [path, state] of pending) if (state.session === session) stop(path);
    },
    invalidate() {
      for (const [path, state] of pending) if (!fresh(state.doc)) stop(path);
    },
    async execute(resource, range) {
      const uri = URI.revive(resource);
      const doc = uri?.scheme === 'file' && docs.get(uri.fsPath);
      if (!doc || !Range.isIRange(range)) return [];
      return query(doc, Range.lift(range), CancellationToken.None);
    },
  };
}
