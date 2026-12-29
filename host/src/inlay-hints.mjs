import { editorQueries } from './editor-queries.mjs';
import { hoverPart } from './hovers.mjs';
import { hintHovers, partOf } from './inlay-hovers.mjs';
import { CancellationToken } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { Range } from 'vs/editor/common/core/range.js';
import { Position } from 'vs/editor/common/core/position.js';
import { InlayHintKind } from 'vs/editor/common/languages.js';
import { EditPositions } from './text-edits.mjs';
import { documentSettings } from './settings.mjs';
import { resourceOf } from './texts.mjs';
import { say } from './words.mjs';

// The commands of the menu of a hint, with what they ask extensions about the
// place that it leads to.
const goTo = {
  definition: ['_executeDefinitionProvider', 'multipleDefinitions', say('No definition found')],
  declaration: ['_executeDeclarationProvider', 'multipleDeclarations', say('No declaration found')],
  typeDefinition: ['_executeTypeDefinitionProvider', 'multipleTypeDefinitions', say('No type definition found')],
  implementation: ['_executeImplementationProvider', 'multipleImplementations', say('No implementation found')],
  references: ['_executeReferenceProvider', 'multipleReferences', say('No references found')],
};
const maxHints = 2000;
const maxLabel = 256;

const plain = text => text.replace(/[\u0000-\u001f\u007f-\u009f\u2028\u2029]/g, ' ').toWellFormed();

// The editor only needs the texts. Leave the full label parts, commands,
// tooltips and text edits intact for the public extension command.
function nativeParts(label) {
  const parts = typeof label === 'string' ? [{ label }] : Array.isArray(label) ? label : [];
  const found = [];
  let room = maxLabel;
  for (const [part, { label: text } = {}] of parts.entries()) {
    if (typeof text !== 'string' || !text || !room) continue;
    found.push({ part, text: plain(text.slice(0, room)) });
    room -= Math.min(room, text.length);
  }
  return found;
}

const cut = (parts, length) => parts.flatMap(({ text, ...part }) => {
  if (length <= 0) return [];
  const shown = text.length > length ? text.slice(0, length).toWellFormed() + '…' : text;
  length -= text.length;
  return [{ ...part, text: shown }];
});

/** With `own`, what the parts of a hint do can be asked for. */
function nativeItems(hints, positions, { longest = 0, own } = {}) {
  const items = [];
  let line, length;
  for (const [index, hint] of hints.entries()) {
    if (items.length === maxHints) break;
    const { lineNumber, column } = hint.position;
    try {
      positions.offset(lineNumber, column);
    } catch { continue; } // Never split a UTF-16 surrogate in the native editor.
    let parts = nativeParts(hint.label);
    let label = parts.map(part => part.text).join('');
    if (!label.trim()) continue;
    if (line !== lineNumber) [line, length] = [lineNumber, 0];
    // The limit is for all hints of a line together.
    if (longest && length > longest) continue;
    length += label.length;
    if (longest && length > longest) {
      parts = cut(parts, label.length + longest - length);
      label = parts.map(part => part.text).join('');
    }
    const item = { position: { line: lineNumber - 1, character: column - 1 }, label };
    if (hint.kind === InlayHintKind.Type || hint.kind === InlayHintKind.Parameter) item.kind = hint.kind;
    if (typeof hint.paddingLeft === 'boolean') item.paddingLeft = hint.paddingLeft;
    if (typeof hint.paddingRight === 'boolean') item.paddingRight = hint.paddingRight;
    if (own) {
      item.data = { session: own, index, parts: parts.map(({ part, text }) => [part, Buffer.byteLength(text)]) };
    }
    items.push(item);
  }
  return items;
}

export function createInlayHints({ ext, docs, activate, providers, send, configuration, execute, edit }) {
  const features = ext.ExtHostLanguageFeatures;
  const registry = new Map();
  const resolvers = new Set();
  // The hints that editors show, by the session of their request.
  const shown = new Map();
  const events = new Map();
  const queries = editorQueries(docs, send);
  const { fresh, cancel, invalidate, dismiss } = queries;
  // What cells show after they ran, for one version of their text.
  const notes = new Map();
  let frame, inlineProvider;

  function enabled(doc, pressed) {
    const value = documentSettings(configuration, doc).getValue('editor.inlayHints.enabled');
    if (value === 'onUnlessPressed' || value === 'offUnlessPressed') return (value === 'offUnlessPressed') === !!pressed;
    return value !== false && value !== 'off';
  }

  function notify() {
    send({ type: 'refreshInlayHints', enabled: registry.size > 0 || !!frame || notes.size > 0 });
  }

  function refresh() {
    cancel();
    notify();
  }

  /** Keep what editors show, so that it can be asked about. Editors beside each
   *  other can show different parts of one file. */
  function hold(key, session, state) {
    const all = [...shown];
    const over = all.filter(([, old]) => old.key === key).slice(0, -3);
    for (const [other, old] of [...over, ...all.filter(([, old]) => !docs.get(old.doc.path))]) {
      if (shown.delete(other)) release(old.caches);
    }
    if (state.hints.length) shown.set(session, { key, ...state });
    else release(state.caches);
  }

  function release(caches) {
    for (const [handle, id] of caches) features.$releaseInlayHints(handle, id).catch(console.warn);
  }

  /** A hint on the screen, with everything that its provider says about it. */
  async function resolved([session, index]) {
    const state = shown.get(session);
    const hint = state?.hints[index];
    if (!hint) return;
    const handle = state.owners.get(hint);
    if (registry.has(handle) && resolvers.has(handle) && !state.asked.has(index)) {
      const asking = features.$resolveInlayHint(handle, hint.cacheId, CancellationToken.None);
      state.asked.set(index, asking.then(more => {
        for (const key of ['tooltip', 'label', 'textEdits']) if (more?.[key] !== undefined) hint[key] = more[key];
      }, console.warn));
    }
    await state.asked.get(index);
    return { hint, doc: state.doc };
  }

  async function query(doc, range, token, positions, kept) {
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
    const caches = kept?.caches ?? [];
    try {
      const lists = await Promise.all(handles.map(async handle => {
        try {
          const result = await features.$provideInlayHints(handle, uri, range, token);
          if (result?.cacheId != null) caches.push([handle, result.cacheId]);
          if (registry.has(handle) && Array.isArray(result?.hints)) {
            if (kept) for (const hint of result.hints) kept.owners.set(hint, handle);
            return result.hints;
          }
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
      if (!kept && caches.length) setTimeout(release, 0, caches).unref();
    }
  }

  function request({ session, path, version, start, end, debugContext, view, pressed }) {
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
      const state = { doc, caches: [], owners: new Map(), asked: new Map() };
      const [hints, inline] = await Promise.all([
        enabled(doc, pressed) ? query(doc, range, token, positions, state) : [],
        paused ? inlineProvider(doc, range, positions, frame, token) : [],
      ]);
      if (token.isCancellationRequested) release(state.caches);
      else {
        hold(`${path}\n${view ?? ''}`, session, { ...state, hints });
        const settings = documentSettings(configuration, doc);
        const longest = settings.getValue('editor.inlayHints.maximumLength');
        const items = nativeItems(hints, positions, {
          longest: Number.isFinite(longest) ? Math.max(0, Math.trunc(longest)) : 43, own: session,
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
      $registerInlayHintsProvider(handle, selector, supportsResolve, eventHandle) {
        registry.set(handle, selector);
        if (supportsResolve) resolvers.add(handle);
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
      resolvers.delete(handle);
      for (const [event, owner] of events) if (owner === handle) events.delete(event);
      refresh();
    },
    request, cancel, refresh,
    /** What a hover over a part of a hint says. */
    async hovers([session, index, part]) {
      const found = await resolved([session, index]);
      return found ? hintHovers(found.hint, part, documentSettings(configuration, found.doc), async ({ uri, range }) => {
        const hovers = await execute('_executeHoverProvider', [URI.revive(uri), Range.getStartPosition(range)]).catch(console.warn);
        return (hovers ?? []).map(hover => hoverPart(hover.contents));
      }) : [];
    },
    /** The mouse is over a part, so the editor has to know what a click there does. */
    async aim({ key }) {
      const found = await resolved(key);
      if (!found) return;
      const { location, command } = partOf(found.hint, key[2]);
      send({ type: 'inlayHint', key, known: { location: !!location, command: command && (command.title || command.id),
        edits: !!found.hint.textEdits?.length } });
    },
    /** Follow a part, do something from its menu, or insert the hint. */
    async press({ key, what }) {
      const found = await resolved(key);
      if (!found) return;
      const { hint, doc } = found;
      if (what === 'insert') {
        if (hint.textEdits?.length && fresh(doc)) await edit(doc.path, doc.version, hint.textEdits);
        return;
      }
      const { location, command } = partOf(hint, key[2]);
      if (location && what !== 'command') {
        const [ask, several, none] = goTo[what] ?? goTo.definition;
        const uri = URI.revive(location.uri);
        const places = await execute(ask, [uri, Range.getStartPosition(location.range)]);
        // Where nothing knows more about the place, it is the answer itself.
        const answer = places?.length || what !== 'link' ? places ?? [] : [{ uri, range: location.range }];
        const multiple = documentSettings(configuration, doc).getValue('editor.gotoLocation.' + several);
        await execute('editor.action.goToLocations', [resourceOf(doc.path), hint.position, answer, multiple, none]);
      } else if (command) await execute(command.id, command.arguments ?? []);
    },
    dismiss, invalidate,
    async execute(resource, range) {
      const uri = URI.revive(resource);
      const doc = docs.at(uri);
      if (!doc || !Range.isIRange(range)) return [];
      return query(doc, Range.lift(range), CancellationToken.None);
    },
  };
}
