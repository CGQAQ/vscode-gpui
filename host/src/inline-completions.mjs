import { randomUUID } from 'node:crypto';
import { timeout } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { Range } from 'vs/editor/common/core/range.js';
import { DEFAULT_WORD_REGEXP, getWordAtText } from 'vs/editor/common/core/wordHelper.js';
import {
  InlineCompletionEndOfLifeReasonKind as End, InlineCompletionTriggerKind as Trigger, PartialAcceptTriggerKind,
} from 'vs/editor/common/languages.js';
import { applied, inlineEdit, renameIn } from './inline-edits.mjs';
import { absoluteTabstops, expandSnippet } from './snippets.mjs';
import { mostText } from './text-encoding.mjs';
import { trackedSpans } from './tracked-edits.mjs';
import { EditPositions } from './text-edits.mjs';
import { documentSettings } from './settings.mjs';
import { keyOf, resourceOf } from './texts.mjs';

const maxItems = 20;
const longestDelay = 10000;
const same = (a, b) => a.line === b.line && a.character === b.character;
const unified = text => text.replace(/\r\n|\r/g, '\n');
const origin = { line: 0, character: 0 };
const nextWord = new RegExp(DEFAULT_WORD_REGEXP.source, DEFAULT_WORD_REGEXP.flags.replace('g', ''));

// Follow Code OSS's word and line boundaries. Accept leading punctuation
// separately from the next identifier, stopping at an earlier whitespace run.
function acceptedLength(entry, partial) {
  const { text, item } = entry;
  if (!partial || typeof item.insertText !== 'string') return text.length;
  if (partial === 'line') {
    const newline = text.indexOf('\n');
    return newline === -1 ? text.length : newline + 1;
  }
  const word = nextWord.exec(text);
  const end = word ? word.index || word[0].length : text.length;
  const space = /\s+/.exec(text);
  return space ? Math.min(end, space.index + space[0].length) : end;
}

// The native preview is an insertion at the caret. A provider may replace
// the surrounding word, but only if all existing text on both sides survives
// unchanged. Never accept a deletion the preview couldn't show.
function candidate(item, state, positions, defaultRange, snippetContext) {
  if (item.uri || item.jumpToPosition) return;
  const { event, doc, caret } = state;
  const line = event.position.line + 1;
  const range = item.range ?? defaultRange;
  if (range.startLineNumber !== line || range.endLineNumber !== line) return;
  const start = positions.offset(line, range.startColumn);
  const end = positions.offset(line, range.endColumn);
  if (start > caret || end < caret) return;
  const snippet = item.insertText?.snippet;
  const expanded = typeof snippet === 'string'
    ? expandSnippet(snippet, snippetContext(positions, doc.path, start, start, caret))
    : { text: item.insertText };
  if (typeof expanded.text !== 'string' || expanded.text.length > 65536 || !expanded.text.isWellFormed()) return;
  const full = expanded.text.replace(/\r\n|\r/g, '\n');
  if (full.length <= end - start || !full.startsWith(doc.text.slice(start, caret)) ||
      !full.endsWith(doc.text.slice(caret, end))) return;
  const text = full.slice(caret - start, full.length - (end - caret));
  if (text.length > 8192 || text.split('\n').length > 128 || /[\u0000-\u0008\u000b-\u001f\u007f]/.test(text)) return;
  return { text, full, start, tabstops: expanded.tabstops, item };
}

function transaction({ doc, caret }, entry, insert) {
  const { path, version } = doc;
  const text = doc.text.slice(0, caret) + insert + doc.text.slice(caret);
  const { lineNumber, column } = new EditPositions(text).getPosition(caret + insert.length);
  return {
    path, version, text, position: { line: lineNumber - 1, character: column - 1 },
    tabstops: absoluteTabstops(entry.tabstops, doc.text, entry.start),
    spans: trackedSpans(doc.text, [{ start: caret, end: caret, text: insert, forceMoveMarkers: false }]),
  };
}

export function createInlineCompletions({ ext, docs, active, activate, providers, send, request, configuration, execute, snippetContext, rename, grammars, read, show }) {
  const features = ext.ExtHostLanguageFeatures;
  const registry = new Map(), events = new Set(), groups = new Map();
  let current;
  // What has its file opened now, and goes on there.
  let moving;

  function fresh(state) {
    const { path, position, version } = state.event;
    const doc = docs.get(path);
    return current === state && doc && path === active() && doc.version === version &&
      doc.text === state.doc.text && doc.languageId === state.doc.languageId &&
      // The cursor may go to a change elsewhere.
      (!!state.change || same(position, doc.anchor ?? origin) && same(position, doc.activePosition ?? doc.anchor ?? origin));
  }

  function free(handle, pid, kind) {
    features.$freeInlineCompletionsList(handle, pid, { kind }).catch(console.warn);
  }

  function release(state, kind, accepted, rejected) {
    if (current === state) current = undefined;
    for (const entry of state.change ? [state.change] : state.items) {
      const { handle, item: { pid, idx } } = entry;
      if (!events.has(handle)) continue;
      const reason = entry === accepted ? { kind: End.Accepted, alternativeAction: !!state.renames }
        : entry === rejected ? { kind: End.Rejected } : { kind: End.Ignored, userTypingDisagreed: false };
      if (entry === rejected) features.$handleInlineCompletionRejection(handle, pid, idx).catch(console.warn);
      features.$handleInlineCompletionEndOfLifetime(handle, pid, idx, reason).catch(console.warn);
    }
    for (const [handle, pid] of state.lists) free(handle, pid, kind);
    state.source.dispose();
  }

  function cancel(rejected = false) {
    if (!current) return;
    const state = current;
    current = undefined;
    state.source.cancel();
    // The edit ACK and any follow-up command still need the list's cached arguments.
    if (state.applying) return;
    release(state, rejected ? 'notTaken' : 'tokenCancellation', undefined, rejected ? state.shown : undefined);
  }

  /**
   * Has the app ask again. A question without an answer ends now. What is
   * shown stays until the app lets go of it, as it may have been accepted
   * just now.
   */
  function again(more) {
    if (!current?.sent) cancel();
    send({ type: 'refreshInlineCompletions', enabled: registry.size > 0, ...more });
  }
  const refresh = () => again();

  /** A provider has something new, which can come without typing. */
  function changed(handle) {
    if (!registry.has(handle)) return;
    const shown = current && (current.change ?? current.items[0]);
    const doc = docs.get(active());
    if (shown && shown.handle !== handle) return;
    const edits = doc && documentSettings(configuration, doc).getValue('editor.inlineSuggest.triggerCommandOnProviderChange') === true;
    again({ only: edits ? 'edits' : String(handle) });
  }

  /** What an extension wants to change elsewhere than at the cursor, also in another file. */
  async function changeOf({ handle, item }, { doc, event, caret, source, arrives }, settings, positions, defaultRange) {
    let cursor = { lineNumber: event.position.line + 1, column: event.position.character + 1 };
    if (!arrives && item.showRange && !Range.containsPosition(item.showRange, cursor)) return;
    const uri = item.uri && URI.revive(item.uri);
    const isAway = !!uri && keyOf(uri) !== keyOf(resourceOf(doc.path));
    if (isAway) {
      const key = await read(uri).catch(error => console.warn(error.message));
      doc = key && docs.get(key);
      if (!doc) return;
      positions = new EditPositions(doc.text);
      cursor = { lineNumber: 1, column: 1 };
    }
    const range = item.range ?? defaultRange;
    let text = item.insertText ?? '', tabstops = [];
    if (typeof text !== 'string') {
      const start = positions.offset(range.startLineNumber, range.startColumn);
      ({ text, tabstops } = expandSnippet(text.snippet, snippetContext(positions, doc.path, start, start, isAway ? start : caret)));
      tabstops = absoluteTabstops(tabstops, doc.text, start);
    }
    if (text.length > 65536 || !text.isWellFormed()) return;
    const show = item => inlineEdit(item, {
      source: doc.text, cursor, defaultRange, insertText: item.insertText,
      shifting: settings.getValue('editor.inlineSuggest.edits.allowCodeShifting'),
    });
    let found = show({ ...item, insertText: text });
    if (!found) return;
    if (isAway) {
      // It can only be accepted in its own file.
      const file = { path: doc.path, language: doc.languageId, text: unified(doc.text) };
      return { ...found, shown: { ...found.shown, look: 'jump', file }, handle, item, full: text, away: doc };
    }
    // A name can change everywhere instead. The extension knows whether it may.
    const renames = item.supportsRename && !tabstops.length && renameIn(found, doc.text);
    const place = renames && { uri: resourceOf(doc.path), position: renames.position };
    if (renames && await rename.allows(doc, place, renames, item, source.token)) {
      found = { ...show({ insertText: renames.first.text, range: renames.first.range }), renames };
      found.shown.other = 'Rename';
    }
    return { ...found, handle, item, full: text, tabstops };
  }

  /** What the app has opened a file for, if it asks for that. */
  async function arrival({ path, version, moved }) {
    const state = moving;
    moving = undefined;
    if (moved !== state.event.session) return void release(state, 'notTaken');
    // The app says a moment later which editor is in front.
    const isThere = () => path === active() && docs.get(path)?.version === version;
    for (let left = 50; left && !isThere(); left--) await timeout(20);
    return state;
  }

  /** A suggestion goes on in its own file, unless that has changed. */
  async function arrive({ change, lists }, state, ...more) {
    const { away, handle, item } = change, { doc } = state;
    if (keyOf(resourceOf(doc.path)) !== keyOf(resourceOf(away.path)) || unified(doc.text) !== unified(away.text)) return;
    const found = await changeOf({ handle, item }, { ...state, arrives: true }, ...more);
    if (!found || !fresh(state)) return;
    state.lists = lists;
    state.change = { ...found, wasShown: true };
    return { ...found.shown, arrives: true };
  }

  async function complete(event) {
    const { path, session, position, version, automatic, ghost = true, only } = event;
    const before = moving && await arrival(event);
    const doc = docs.get(path);
    const reply = { type: 'inlineCompletions', session, items: [] };
    if (!doc || doc.version !== version || !position || path !== active()) {
      if (before) release(before, 'notTaken');
      return send(reply);
    }
    cancel();
    const state = current = { doc, event, source: new CancellationTokenSource(), items: [], lists: [] };
    let shows = 0;
    try {
      if (!fresh(state)) return;
      const settings = documentSettings(configuration, doc);
      if (automatic && !before && settings.getValue('editor.inlineSuggest.enabled') === false) return;
      const toolbar = settings.getValue('editor.inlineSuggest.showToolbar');
      if (toolbar === 'always' || toolbar === 'never') reply.toolbar = toolbar;
      await activate('onLanguage:' + doc.languageId);
      if (!fresh(state)) return;
      const suppressed = String(settings.getValue('editor.inlineSuggest.experimental.suppressInlineSuggestions') ?? '')
        .toLowerCase().split(',').map(id => id.trim());
      const handles = providers(registry, doc).filter(handle => !suppressed.includes(groups.get(handle))
        && (only == null || only === 'edits' || only === String(handle)));
      if (!handles.length && !before) return;
      const positions = new EditPositions(doc.text);
      const lineNumber = position.line + 1, column = position.character + 1;
      try { state.caret = positions.offset(lineNumber, column); } catch { return; }
      const first = state.caret - position.character;
      const line = doc.text.slice(first, first + positions.getLineLength(lineNumber));
      const word = getWordAtText(column, DEFAULT_WORD_REGEXP, line, 0);
      const defaultRange = {
        startLineNumber: lineNumber, startColumn: word?.startColumn ?? column,
        endLineNumber: lineNumber, endColumn: line.length + 1,
      };
      if (before) {
        reply.change = await arrive(before, state, settings, positions, defaultRange);
        return;
      }
      const now = Date.now();
      const delay = automatic && !event.follows ? Math.trunc(settings.getValue('editor.inlineSuggest.minShowDelay')) || 0 : 0;
      shows = now + Math.min(Math.max(delay, 0), longestDelay);
      const context = {
        triggerKind: automatic ? Trigger.Automatic : Trigger.Explicit,
        requestUuid: randomUUID(), requestIssuedDateTime: now, earliestShownDateTime: shows,
        includeInlineEdits: true, includeInlineCompletions: only !== 'edits',
      };
      // The list of suggestions is open.
      if (event.selected) {
        const { start, text } = event.selected;
        context.selectedSuggestionInfo = {
          text, range: { startLineNumber: lineNumber, startColumn: start + 1, endLineNumber: lineNumber, endColumn: column },
        };
      }
      const uri = resourceOf(path);
      const lists = await Promise.all(handles.map(async handle => {
        try {
          const list = await features.$provideInlineCompletions(handle, uri, { lineNumber, column }, context, state.source.token);
          if (!list) return;
          // Inline provider RPCs can finish after cancellation. Their late
          // reference ids never enter the replacement session.
          if (!fresh(state)) return free(handle, list.pid, 'tokenCancellation');
          state.lists.push([handle, list.pid]);
          return { handle, items: list.items };
        } catch (error) {
          if (fresh(state)) console.warn(error);
        }
      }));
      if (!fresh(state)) return;
      const seen = new Set();
      const bytes = Buffer.byteLength(doc.text);
      const crlf = doc.crlf ?? doc.text.includes('\r\n');
      let change;
      for (const list of lists) {
        if (!list || !registry.has(list.handle)) continue;
        for (const item of list.items.slice(0, 256)) {
          const isEdit = item.isInlineEdit || item.uri || item.jumpToPosition;
          if (isEdit && !event.selected) change = { handle: list.handle, item };
          if (isEdit || !ghost || only === 'edits') continue;
          let entry;
          try { entry = candidate(item, state, positions, defaultRange, snippetContext); }
          catch { continue; } // Invalid range or malformed snippet.
          if (!entry || seen.has(entry.text)) continue;
          const insert = crlf ? entry.text.replaceAll('\n', '\r\n') : entry.text;
          if (bytes + Buffer.byteLength(insert) > mostText) continue;
          seen.add(entry.text);
          state.items.push({ ...entry, insert, handle: list.handle });
          reply.items.push({ text: entry.text });
          if (state.items.length === maxItems) return;
        }
      }
      // Text at the cursor comes first.
      if (!change || state.items.length) return;
      let found;
      try { found = await changeOf(change, state, settings, positions, defaultRange); }
      catch (error) { console.warn(error); }
      if (!found || !fresh(state)) return;
      state.change = found;
      reply.change = found.shown;
    } finally {
      if (before && !state.change) release(before, 'notTaken');
      const wait = shows - Date.now();
      if ((state.items.length || state.change) && wait > 0) await timeout(wait, state.source.token).catch(() => {});
      if (current === state) {
        if (!state.items.length && !state.change) release(state, 'empty');
        state.sent = true;
        send(reply);
      }
    }
  }

  function selected(session, index) {
    if (current && current.event.session === session && !current.applying && (current.change || Number.isInteger(index)) && fresh(current)) {
      // The workbench keeps only the chosen alternative after a partial edit.
      // Preserve the original list indices until the provider is released.
      if (current.change) return current.change;
      if (current.partial) return index === 0 ? current.partial : undefined;
      return current.items[index];
    }
  }

  /** The grammar of an extension reads a text with a suggestion in it. The editor has colors of its own until then. */
  async function colors(state, entry, index) {
    const { event, caret } = state;
    const change = entry === state.change ? entry : undefined;
    // There may only be a place to go to.
    if (change && !change.edit) return;
    const doc = change?.away ?? state.doc;
    if (documentSettings(configuration, doc).getValue('editor.inlineSuggest.syntaxHighlightingEnabled') === false) return;
    const first = change ? change.shown.start : event.position.line;
    const count = change ? change.shown.lines.length : entry.text.split('\n').length;
    const text = change ? change.edit.apply(unified(doc.text)) : doc.text.slice(0, caret) + entry.insert + doc.text.slice(caret);
    const rows = await grammars.tokenize(doc.languageId, text, state.source.token);
    if (!rows || current !== state || state.shown !== entry) return;
    const lines = rows.slice(first, first + count).map(row => row.map(([start, end, role]) => [end - start, role]));
    send({ type: 'inlineColors', session: event.session, index: index ?? 0, lines });
  }

  function shown({ session, index }) {
    const entry = selected(session, index);
    if (!entry || entry === current.shown) return;
    current.shown = entry;
    if (!current.event.selected) void colors(current, entry, index);
    const { handle, item: { pid, idx } } = entry;
    if (events.has(handle) && !entry.wasShown) features.$handleInlineCompletionDidShow(handle, pid, idx, entry.full).catch(console.warn);
  }

  function rebase(state, entry, edit, insert, remaining, partial) {
    const doc = docs.get(edit.path);
    if (!doc || doc.version <= edit.version || doc.text !== edit.text || doc.languageId !== state.doc.languageId) return false;
    state.event = { ...state.event, version: doc.version, position: edit.position };
    state.doc = doc;
    if (!fresh(state)) return false;
    state.caret += insert.length;
    state.partial = state.shown = entry;
    entry.text = remaining;
    entry.insert = entry.insert.slice(insert.length);
    const { handle, item: { pid, idx } } = entry;
    if (events.has(handle)) {
      // Provider callbacks count UTF-16 units from the original replacement
      // start, including the prefix that was already in the editor.
      const acceptedLength = doc.text.slice(entry.start, state.caret).replaceAll('\r\n', '\n').length;
      const kind = partial === 'line' ? PartialAcceptTriggerKind.Line : PartialAcceptTriggerKind.Word;
      features.$handleInlineCompletionPartialAccept(handle, pid, idx, acceptedLength, { kind, acceptedLength }).catch(console.warn);
    }
    return true;
  }

  /** Write a change elsewhere, or use the new name everywhere. */
  async function acceptChange(state, entry, other) {
    const { doc } = state, { path, version } = doc, { session } = state.event;
    state.applying = true;
    let accepted;
    try {
      if (other) {
        state.renames = true;
        if (!await rename.apply(doc, { uri: resourceOf(path), ...entry.renames })) return;
      } else {
        const { text, position } = applied(entry, doc.text, entry.item.additionalTextEdits);
        const reply = await request({ type: 'inlineCompletionEdit', session, path, version, text, position, tabstops: entry.tabstops });
        if (!reply.ok) return;
      }
      accepted = entry;
      if (current === state) current = undefined;
      const { command } = entry.item;
      if (command?.id) await execute(command.id, command.arguments);
    } finally {
      release(state, accepted ? 'other' : 'notTaken', accepted);
      if (accepted) goOn();
    }
  }

  /** The cursor is where an extension wanted it. */
  async function jumped({ session }) {
    const entry = selected(session);
    if (entry?.shown.look !== 'jump') return;
    const state = current;
    current = undefined;
    if (entry.away) return follow(state);
    release(state, 'other', entry);
    goOn();
  }

  /** The app shows the file that a suggestion is for, and then asks for it again. */
  async function follow(state) {
    if (moving) release(moving, 'notTaken');
    moving = state;
    let isOpen = false;
    try { isOpen = !!await show(URI.revive(state.change.item.uri)); }
    catch (error) { console.warn(error); }
    if (moving !== state) return;
    if (isOpen) return send({ type: 'refreshInlineCompletions', enabled: true, follows: true, moved: state.event.session });
    moving = undefined;
    release(state, 'notTaken');
  }

  /** Something was accepted, and more can follow right away. */
  const goOn = () => send({ type: 'refreshInlineCompletions', enabled: registry.size > 0, follows: true });

  async function accept({ session, index, partial, other }) {
    const entry = selected(session, index);
    if (entry && current.change) {
      if (entry.shown.look !== 'jump' && (!other || entry.renames)) await acceptChange(current, entry, other);
      return;
    }
    // The app waits for an answer.
    if (!entry && current?.event.session !== session) send({ type: 'dismissInlinePreview', session });
    if (!entry || (partial != null && partial !== 'word' && partial !== 'line')) return;
    const state = current;
    const length = acceptedLength(entry, partial);
    const remaining = entry.text.slice(length);
    const prefix = entry.text.slice(0, length);
    const insert = entry.insert.includes('\r\n') ? prefix.replaceAll('\n', '\r\n') : prefix;
    state.applying = true;
    let accepted;
    try {
      const edit = transaction(state, entry, insert);
      if (remaining) edit.remaining = remaining;
      const reply = await request({ type: 'inlineCompletionEdit', session, ...edit }, state.source.token);
      if (!reply.ok || current !== state) return;
      if (remaining) {
        state.applying = !rebase(state, entry, edit, insert, remaining, partial);
        return;
      }
      accepted = entry;
      current = undefined;
      const { command } = entry.item;
      if (command?.id) await execute(command.id, command.arguments);
    } finally {
      if (state.applying) {
        if (remaining) send({ type: 'dismissInlinePreview', session });
        release(state, accepted ? 'other' : 'notTaken', accepted);
        if (accepted) goOn();
      }
    }
  }

  return {
    services: {
      $registerInlineCompletionsSupport(handle, selector, supportsEvents, extension, _version, group) {
        registry.set(handle, selector);
        groups.set(handle, group ?? extension);
        if (supportsEvents) events.add(handle);
        // Registration may be triggered by the activation inside complete().
        send({ type: 'refreshInlineCompletions', enabled: true });
      },
      $emitInlineCompletionsChange: changed,
      $emitInlineCompletionModelInfoChange(handle) { if (registry.has(handle)) refresh(); },
      $emitInlineCompletionProviderOptionsChange(handle) { if (registry.has(handle)) refresh(); },
    },
    unregister(handle) {
      if (!registry.delete(handle)) return;
      events.delete(handle);
      groups.delete(handle);
      refresh();
    },
    complete, accept, jumped, shown, cancel, refresh,
    /** Whether suggestions at the cursor can come for a document. */
    serves: doc => providers(registry, doc).length > 0 &&
      documentSettings(configuration, { path: doc.path, languageId: doc.languageId }).getValue('editor.inlineSuggest.enabled') !== false,
    /** `taken` is how much of the text came with a suggestion of the list. */
    dismiss({ session, rejected, taken }) {
      if (current?.event.session !== session) return;
      const { shown } = current;
      if (taken && shown?.item && events.has(shown.handle)) {
        const { handle, item: { pid, idx } } = shown, kind = PartialAcceptTriggerKind.Suggest;
        features.$handleInlineCompletionPartialAccept(handle, pid, idx, taken, { kind, acceptedLength: taken }).catch(console.warn);
      }
      cancel(rejected);
    },
    invalidate() {
      if (current && !current.applying && !fresh(current)) cancel();
    },
  };
}
