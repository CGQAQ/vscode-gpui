import { randomUUID } from 'node:crypto';
import { timeout } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { DEFAULT_WORD_REGEXP, getWordAtText } from 'vs/editor/common/core/wordHelper.js';
import {
  InlineCompletionEndOfLifeReasonKind as End, InlineCompletionTriggerKind as Trigger, PartialAcceptTriggerKind,
} from 'vs/editor/common/languages.js';
import { absoluteTabstops, expandSnippet } from './snippets.mjs';
import { EditPositions } from './text-edits.mjs';
import { documentSettings } from './settings.mjs';
import { resourceOf } from './texts.mjs';

const maxItems = 20;
const maxDocument = 16 * 1024 * 1024;
const longestDelay = 10000;
const same = (a, b) => a.line === b.line && a.character === b.character;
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
  if (item.isInlineEdit || item.uri || item.jumpToPosition) return;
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
  };
}

export function createInlineCompletions({ ext, docs, active, activate, providers, send, request, configuration, execute, snippetContext }) {
  const features = ext.ExtHostLanguageFeatures;
  const registry = new Map(), events = new Set(), groups = new Map();
  let current;

  function fresh(state) {
    const { path, position, version } = state.event;
    const doc = docs.get(path);
    return current === state && doc && path === active() && doc.version === version &&
      doc.text === state.doc.text && doc.languageId === state.doc.languageId &&
      same(position, doc.anchor ?? origin) && same(position, doc.activePosition ?? doc.anchor ?? origin);
  }

  function free(handle, pid, kind) {
    features.$freeInlineCompletionsList(handle, pid, { kind }).catch(console.warn);
  }

  function release(state, kind, accepted, rejected) {
    if (current === state) current = undefined;
    for (const entry of state.items) {
      const { handle, item: { pid, idx } } = entry;
      if (!events.has(handle)) continue;
      const reason = entry === accepted ? { kind: End.Accepted, alternativeAction: false }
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

  function refresh() {
    cancel();
    send({ type: 'refreshInlineCompletions', enabled: registry.size > 0 });
  }

  async function complete(event) {
    const { path, session, position, version, automatic } = event;
    const doc = docs.get(path);
    const reply = { type: 'inlineCompletions', session, items: [] };
    if (!doc || doc.version !== version || !position || path !== active()) return send(reply);
    cancel();
    const state = current = { doc, event, source: new CancellationTokenSource(), items: [], lists: [] };
    let shows = 0;
    try {
      if (!fresh(state)) return;
      const settings = documentSettings(configuration, doc);
      if (automatic && settings.getValue('editor.inlineSuggest.enabled') === false) return;
      const toolbar = settings.getValue('editor.inlineSuggest.showToolbar');
      if (toolbar === 'always' || toolbar === 'never') reply.toolbar = toolbar;
      await activate('onLanguage:' + doc.languageId);
      if (!fresh(state)) return;
      const suppressed = String(settings.getValue('editor.inlineSuggest.experimental.suppressInlineSuggestions') ?? '')
        .toLowerCase().split(',').map(id => id.trim());
      const handles = providers(registry, doc).filter(handle => !suppressed.includes(groups.get(handle)));
      if (!handles.length) return;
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
      const now = Date.now();
      const delay = automatic ? Math.trunc(settings.getValue('editor.inlineSuggest.minShowDelay')) || 0 : 0;
      shows = now + Math.min(Math.max(delay, 0), longestDelay);
      const context = {
        triggerKind: automatic ? Trigger.Automatic : Trigger.Explicit,
        requestUuid: randomUUID(), requestIssuedDateTime: now, earliestShownDateTime: shows,
        includeInlineEdits: false, includeInlineCompletions: true,
      };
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
      for (const list of lists) {
        if (!list || !registry.has(list.handle)) continue;
        for (const item of list.items.slice(0, 256)) {
          let entry;
          try { entry = candidate(item, state, positions, defaultRange, snippetContext); }
          catch { continue; } // Invalid range or malformed snippet.
          if (!entry || seen.has(entry.text)) continue;
          const insert = crlf ? entry.text.replaceAll('\n', '\r\n') : entry.text;
          if (bytes + Buffer.byteLength(insert) > maxDocument) continue;
          seen.add(entry.text);
          state.items.push({ ...entry, insert, handle: list.handle });
          reply.items.push({ text: entry.text });
          if (state.items.length === maxItems) return;
        }
      }
    } finally {
      const wait = shows - Date.now();
      if (state.items.length && wait > 0) await timeout(wait, state.source.token).catch(() => {});
      if (current === state) {
        if (!state.items.length) release(state, 'empty');
        send(reply);
      }
    }
  }

  function selected(session, index) {
    if (current && current.event.session === session && !current.applying && Number.isInteger(index) && fresh(current)) {
      // The workbench keeps only the chosen alternative after a partial edit.
      // Preserve the original list indices until the provider is released.
      if (current.partial) return index === 0 ? current.partial : undefined;
      return current.items[index];
    }
  }

  function shown({ session, index }) {
    const entry = selected(session, index);
    if (!entry || entry === current.shown) return;
    current.shown = entry;
    const { handle, item: { pid, idx } } = entry;
    if (events.has(handle)) features.$handleInlineCompletionDidShow(handle, pid, idx, entry.full).catch(console.warn);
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

  async function accept({ session, index, partial }) {
    const entry = selected(session, index);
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
      $emitInlineCompletionsChange(handle) { if (registry.has(handle)) refresh(); },
      $emitInlineCompletionModelInfoChange(handle) { if (registry.has(handle)) refresh(); },
      $emitInlineCompletionProviderOptionsChange(handle) { if (registry.has(handle)) refresh(); },
    },
    unregister(handle) {
      if (!registry.delete(handle)) return;
      events.delete(handle);
      groups.delete(handle);
      refresh();
    },
    complete, accept, shown, cancel, refresh,
    /** Whether suggestions at the cursor can come for a document. */
    serves: doc => providers(registry, doc).length > 0 &&
      documentSettings(configuration, { path: doc.path, languageId: doc.languageId }).getValue('editor.inlineSuggest.enabled') !== false,
    dismiss({ session, rejected }) {
      if (current?.event.session === session) cancel(rejected);
    },
    invalidate() {
      if (current && !current.applying && !fresh(current)) cancel();
    },
  };
}
