import { editorQueries } from './editor-queries.mjs';
import { CancellationToken } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { Range } from 'vs/editor/common/core/range.js';
import { Position } from 'vs/editor/common/core/position.js';
import { InlayHintKind } from 'vs/editor/common/languages.js';
import { EditPositions } from './text-edits.mjs';
import { documentSettings } from './settings.mjs';
import { resourceOf } from './texts.mjs';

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

function nativeItems(hints, positions, { longest = 0, padding = false } = {}) {
  const items = [];
  let line, length;
  for (const hint of hints) {
    if (items.length === maxHints) break;
    const { lineNumber, column } = hint.position;
    try {
      positions.offset(lineNumber, column);
    } catch { continue; } // Never split a UTF-16 surrogate in the native editor.
    let label = nativeLabel(hint.label);
    if (!label.trim()) continue;
    if (line !== lineNumber) [line, length] = [lineNumber, 0];
    // The limit is for all hints of a line together.
    if (longest && length > longest) continue;
    length += label.length;
    if (longest && length > longest) label = label.slice(0, longest - length).toWellFormed() + '…';
    if (padding) label = '\u200a' + label + '\u200a';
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
  const queries = editorQueries(docs, send);
  const { fresh, cancel, invalidate, dismiss } = queries;
  // What cells show after they ran, for one version of their text.
  const notes = new Map();
  let frame, inlineProvider;

  function enabled(doc) {
    const value = documentSettings(configuration, doc).getValue('editor.inlayHints.enabled');
    return value !== false && value !== 'off' && value !== 'offUnlessPressed';
  }

  function notify() {
    send({ type: 'refreshInlayHints', enabled: registry.size > 0 || !!frame || notes.size > 0 });
  }

  function refresh() {
    cancel();
    notify();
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
    const uri = resourceOf(doc.path);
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

  function request({ session, path, version, start, end, debugContext, view }) {
    const reply = { type: 'inlayHints', session, path, version, items: [] };
    return queries.request(reply, async (doc, token) => {
      if (!start || !end || start.line > end.line ||
          (start.line === end.line && start.character > end.character)) return;
      const positions = new EditPositions(doc.text);
      const range = new Range(start.line + 1, start.character + 1, end.line + 1, end.character + 1);
      const paused = frame?.path === path && frame.context === debugContext;
      const own = notes.get(path);
      const noted = own?.version === doc.version ? own.hints.filter(hint => range.containsPosition(hint.position)) : [];
      // Debug values share the editor's inline layout, but use a separate
      // setting and never appear in executeInlayHintProvider results.
      const [hints, inline] = await Promise.all([
        enabled(doc) ? query(doc, range, token, positions) : [],
        paused ? inlineProvider(doc, range, positions, frame, token) : [],
      ]);
      if (!token.isCancellationRequested) {
        const settings = documentSettings(configuration, doc);
        const longest = settings.getValue('editor.inlayHints.maximumLength');
        const items = nativeItems(hints, positions, {
          longest: Number.isFinite(longest) ? Math.max(0, Math.trunc(longest)) : 43,
          padding: settings.getValue('editor.inlayHints.padding') === true,
        });
        if (inline.length || noted.length) {
          const values = nativeItems([...inline, ...noted], positions);
          if (items.length + values.length > maxHints) items.length = maxHints - values.length;
          items.push(...values);
          items.sort((a, b) => a.position.line - b.position.line || a.position.character - b.position.character);
        }
        return { items };
      }
    }, view);
  }

  return {
    setInlineProvider(provider) { inlineProvider = provider; },
    setInlineFrame(next) {
      if (!frame && !next) return;
      frame = next;
      refresh();
    },
    refreshInlineValues() { if (frame) refresh(); },
    setNotes(path, version, hints) {
      for (const key of notes.keys()) if (!docs.get(key)) notes.delete(key);
      if (hints?.length) notes.set(path, { version, hints });
      else if (!notes.delete(path)) return;
      refresh();
    },
    services: {
      $registerInlayHintsProvider(handle, selector, _supportsResolve, eventHandle) {
        registry.set(handle, selector);
        if (eventHandle != null) events.set(eventHandle, handle);
        // Registration can itself be the result of activating a pending query.
        notify();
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
    dismiss, invalidate,
    async execute(resource, range) {
      const uri = URI.revive(resource);
      const doc = docs.at(uri);
      if (!doc || !Range.isIRange(range)) return [];
      return query(doc, Range.lift(range), CancellationToken.None);
    },
  };
}
