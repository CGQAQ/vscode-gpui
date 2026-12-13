import { URI } from 'vs/base/common/uri.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { FuzzyScore, fuzzyScore } from 'vs/base/common/filters.js';
import { compareIgnoreCase } from 'vs/base/common/strings.js';
import { PositionOffsetTransformer } from 'vs/editor/common/core/text/positionToOffset.js';
import { absoluteTabstops, expandSnippet } from './snippets.mjs';
import { createCompletionApi } from './completion-api.mjs';
import { EditPositions } from './text-edits.mjs';
import { CompletionItemKind, CompletionItemInsertTextRule, CompletionTriggerKind } from 'vs/editor/common/languages.js';
import { ISuggestDataDtoField as field, ISuggestResultDtoField as list } from 'vs/workbench/api/common/extHost.protocol.js';

const limit = 2000;
const start = { line: 0, character: 0 };
const equal = (a, b) => a.line === b.line && a.character === b.character;
const wirePosition = (line, column) => ({ line: line - 1, character: column - 1 });

// Scan only up to the current line. Offsets in the document and the
// provider's insertion ranges both count UTF-16 code units.
function leadingText(text, position) {
  let offset = 0;
  for (let i = 0; i < position.line; i++) {
    offset = text.indexOf('\n', offset) + 1;
    if (!offset) return '';
  }
  return text.slice(offset, offset + position.character);
}

function automaticRequest({ position, triggerCharacter }, text, handles, triggers) {
  const leading = leadingText(text, position);
  const invoke = { triggerKind: CompletionTriggerKind.Invoke };
  if (typeof triggerCharacter !== 'string' || !/^.$/u.test(triggerCharacter) || !leading.endsWith(triggerCharacter)) {
    return { handles: [], context: invoke };
  }
  const exact = handles.filter(handle => triggers.get(handle)?.has(triggerCharacter));
  if (exact.length) {
    return { handles: exact, context: { triggerKind: CompletionTriggerKind.TriggerCharacter, triggerCharacter } };
  }
  // The upstream scorer considers at most 128 UTF-16 units.
  const word = leading.slice(-128).match(/[$\p{ID_Continue}]+$/u)?.[0];
  if (!word || !Number.isNaN(Number(word))) return { handles: [], context: invoke };
  return { handles, context: invoke, leading, word };
}

function matchScore({ range, dto, label }, position, { leading }) {
  if (range.startLineNumber !== position.line + 1 || range.endLineNumber !== position.line + 1 ||
      range.startColumn < 1 || range.startColumn > position.character + 1 || range.endColumn < position.character + 1) {
    return undefined;
  }
  // Explicit trigger characters (e.g. the dot in math.) don't form a
  // word. For quick suggestions, score each provider's own replacement span.
  if (!leading) return 0;
  const prefix = leading.slice(range.startColumn - 1).trimStart();
  // A zero-width insertion can append a suffix to the word already typed.
  if (!prefix) return FuzzyScore.Default[0];
  const filter = dto[field.filterText] ?? label;
  if (typeof filter !== 'string') return undefined;
  return fuzzyScore(prefix, prefix.toLowerCase(), 0, filter, filter.toLowerCase(), 0)?.[0];
}

function rank(items) {
  // Stable ties retain selector priority, registration and provider order.
  items.sort((a, b) => b.score - a.score || compareIgnoreCase(a.sort, b.sort));
  if (items.length > limit) items.length = limit;
}

// Consider whole words, including prefixes like "for-of" that start
// before the current word. Never replace a suffix of a longer identifier.
function* snippetSuggestions(snippets, leading, position) {
  const tail = leading.slice(-256);
  const word = tail.match(/[$\p{ID_Continue}]+$/u)?.[0] ?? '';
  if (word.length === tail.length && tail.length < leading.length) return;
  const starts = [];
  // Scan code point boundaries once per query. Skip a partial word at
  // the left edge of the bounded prefix window.
  for (const { index } of tail.matchAll(/(?<![$\p{ID_Continue}])(?=\S)|(?=[^$\p{ID_Continue}\s])/gu)) {
    if (index === 0 && leading.length > tail.length) continue;
    const text = tail.slice(index);
    if (text.length > word.length) starts.push({ text, lower: text.toLowerCase() });
  }
  for (const { name, prefix, description, body, source } of snippets) {
    if (!prefix) continue;
    const lower = prefix.toLowerCase();
    const typed = starts.find(s => lower.startsWith(s.lower))?.text ?? word;
    const score = typed ? fuzzyScore(typed, typed.toLowerCase(), 0, prefix, lower, 0)?.[0] : 0;
    if (score === undefined) continue;
    const column = position.character + 1, line = position.line + 1;
    yield {
      contributed: true, label: prefix, detail: (description || name) + ' (' + source + ')', score, sort: prefix,
      range: { startLineNumber: line, startColumn: column - typed.length, endLineNumber: line, endColumn: column },
      dto: {
        [field.kind]: CompletionItemKind.Snippet, [field.insertText]: body,
        [field.insertTextRules]: CompletionItemInsertTextRule.InsertAsSnippet,
      },
    };
  }
}

function insertion({ dto, label, range }, positions, path, snippetContext, caret) {
  const text = dto[field.insertText] ?? label;
  const rules = dto[field.insertTextRules];
  if (!(rules & CompletionItemInsertTextRule.InsertAsSnippet)) return { text };
  if (!positions) return expandSnippet(text);
  const start = positions.offset(range.startLineNumber, range.startColumn, 'completion');
  const context = snippetContext(positions, path, start, start, caret);
  if (rules & CompletionItemInsertTextRule.KeepWhitespace) context.indent = '';
  return expandSnippet(text, context);
}

// Validate the whole transaction before handing it to the native editor.
// Code - OSS's offset transformer ordinarily clamps out-of-bounds positions.
function transaction(source, { path, position: caret }, item, additional = [], snippetContext) {
  const positions = new EditPositions(source);
  const newline = source.includes('\r\n') ? '\r\n' : '\n';
  const offset = (line, column) => positions.offset(line, column, 'completion');
  const { range } = item;
  if (range.startLineNumber !== caret.line + 1 || range.endLineNumber !== caret.line + 1 ||
      range.startColumn > caret.character + 1 || range.endColumn < caret.character + 1) {
    throw new Error('Completion range does not contain the cursor');
  }
  if (additional.length > limit) throw new Error('Too many completion edits');
  const primary = { range, ...insertion(item, positions, path, snippetContext, offset(caret.line + 1, caret.character + 1)) };
  let size = 0;
  const edits = [primary, ...additional].map(edit => {
    const { range, text } = edit;
    if (typeof text !== 'string' || !text.isWellFormed() || text.includes('\0')) {
      throw new Error('Invalid completion text');
    }
    size += text.length;
    if (size > 16 * 1024 * 1024) throw new Error('Completion edits are too large');
    return {
      start: offset(range.startLineNumber, range.startColumn), end: offset(range.endLineNumber, range.endColumn),
      text: text.replace(/\r\n|\r|\n/g, newline), primary: edit === primary,
    };
  }).sort((a, b) => a.start - b.start || a.end - b.end);
  let text = '', cursor = 0, final, lastInsertion, tabstops;
  for (const edit of edits) {
    if (edit.start < cursor || edit.end < edit.start || edit.end === lastInsertion) {
      throw new Error('Overlapping or invalid completion edits');
    }
    text += source.slice(cursor, edit.start);
    if (edit.primary) tabstops = absoluteTabstops(primary.tabstops, text);
    text += edit.text;
    if (edit.primary) final = text.length;
    if (edit.start === edit.end) lastInsertion = edit.start;
    cursor = edit.end;
  }
  text += source.slice(cursor);
  if (Buffer.byteLength(text) > 16 * 1024 * 1024) throw new Error('Completion result is too large');
  const { lineNumber, column } = new PositionOffsetTransformer(text).getPosition(final);
  return { text, position: wirePosition(lineNumber, column), tabstops };
}

export function createCompletions({ ext, docs, active, activate, providers, request, send, execute, snippetFiles, snippetContext, configuration }) {
  const features = ext.ExtHostLanguageFeatures;
  const registry = new Map();
  const triggers = new Map();
  const resolvable = new Set();
  let current;

  function fresh(state) {
    const { path, version, session, position, anchor = position } = state.event;
    const doc = docs.get(path);
    return current === state && doc?.version === version && doc.text === state.text &&
      doc.languageId === state.languageId && (session == null || (path === active() &&
        equal(position, doc.activePosition ?? doc.anchor ?? start) && equal(anchor, doc.anchor ?? start)));
  }

  // The extension host owns both lazy item data and opaque command
  // arguments for the lifetime of each list, including command execution.
  function release(state) {
    if (current === state) current = undefined;
    state.source.dispose();
    for (const [handle, id] of state.lists) features.$releaseCompletionItems(handle, id).catch(console.warn);
  }

  function cancel() {
    const state = current;
    if (!state) return;
    current = undefined;
    state.source.cancel();
    // In-flight operations release in their own finally block.
    if (state.phase === 'ready') release(state);
  }

  async function complete(event) {
    cancel();
    const { path, version, position, session } = event;
    const doc = docs.get(path);
    if (!doc || doc.version !== version) return;
    const state = current = {
      event, text: doc.text, languageId: doc.languageId, source: new CancellationTokenSource(),
      phase: 'loading', lists: [], items: [],
    };
    try {
      if (!fresh(state)) return;
      // Match document opening. Generic providers such as Emmet can still
      // be registering when a completion is requested on the first line.
      await Promise.all([activate('onLanguage:' + doc.languageId), activate('onLanguage')]);
      const pos = { lineNumber: position.line + 1, column: position.character + 1 };
      const items = [];
      const handles = providers(registry, doc);
      const query = event.automatic ? automaticRequest(event, doc.text, handles, triggers)
        : { handles, context: { triggerKind: CompletionTriggerKind.Invoke } };
      for (const handle of query.handles) {
        if (!fresh(state)) return;
        let result;
        try {
          result = await features.$provideCompletionItems(handle, URI.file(path), pos, query.context, state.source.token);
        } catch (error) {
          if (fresh(state)) console.warn(error);
          continue;
        }
        if (!result) continue;
        if (typeof result.x === 'number') state.lists.push([handle, result.x]);
        if (!fresh(state)) return;
        for (const dto of result[list.completions]) {
          const label = dto[field.label]?.label ?? dto[field.label];
          if (typeof label !== 'string') continue;
          const detail = dto[field.detail] ?? dto[field.label].detail;
          const ranges = dto[field.range] ?? result[list.defaultRanges];
          // Both the default word span and explicit inserting/replacing
          // ranges use the same DTO. Score against the insertion prefix.
          const { insert, replace } = ranges;
          if (insert && (!replace || insert.startLineNumber !== pos.lineNumber ||
              insert.endLineNumber !== pos.lineNumber || replace.startLineNumber !== pos.lineNumber ||
              replace.endLineNumber !== pos.lineNumber || insert.startColumn !== replace.startColumn ||
              insert.endColumn < pos.column || replace.endColumn < insert.endColumn)) continue;
          const item = { handle, dto, label, detail, range: insert ?? ranges, replace };
          if (event.automatic) {
            item.score = matchScore(item, position, query);
            if (item.score === undefined) continue;
            item.sort = typeof dto[field.sortText] === 'string' ? dto[field.sortText] : label;
            // Keep strong matches from later providers even on large lists.
            if (state.items.length === 2 * limit) rank(state.items);
          }
          if (session == null) {
            const { range } = item;
            items.push({
              label, detail, insertText: insertion(item).text,
              start: wirePosition(range.startLineNumber, range.startColumn),
              end: wirePosition(range.endLineNumber, range.endColumn),
            });
          } else state.items.push(item);
          if (!event.automatic && state.items.length === limit) break;
        }
        if (!event.automatic && state.items.length === limit) break;
      }
      if (!fresh(state)) return;
      if (session != null && (event.automatic ? query.word : state.items.length < limit)) {
        const snippets = await snippetFiles(doc.languageId, path);
        if (!fresh(state)) return;
        if (snippets.length) {
          const leading = query.leading ?? leadingText(doc.text, position);
          for (const item of snippetSuggestions(snippets, leading, position)) {
            state.items.push(item);
            if (!event.automatic && state.items.length === limit) break;
            if (state.items.length === 2 * limit) rank(state.items);
          }
        }
      }
      if (event.automatic) rank(state.items);
      for (const { label, detail, dto } of state.items) items.push({
        label: label.slice(0, 512).toWellFormed(),
        detail: typeof detail === 'string' ? detail.slice(0, 1024).toWellFormed() : undefined,
        kind: dto[field.kind],
      });
      // Match SuggestMemory: preselection breaks ties among the strongest
      // matches, without moving entries or changing their acceptance indices.
      const preferred = state.items.findIndex(item =>
        item.score === state.items[0].score && item.dto[field.preselect] === true);
      send({ type: 'completions', session, path, version, items, preferred: preferred > 0 ? preferred : undefined });
      if (state.items.length) state.phase = 'ready';
    } finally {
      if (state.phase !== 'ready') release(state);
    }
  }

  async function accept({ session, index, alternative }) {
    const state = current;
    if (!state || session !== state.event.session || state.phase !== 'ready') return;
    state.phase = 'resolving';
    try {
      if (!fresh(state) || !Number.isInteger(index) || !state.items[index]) return;
      const item = state.items[index];
      const { handle, dto } = item;
      let resolved;
      if (!item.contributed) {
        if (!registry.has(handle)) return;
        if (resolvable.has(handle) && dto.x) {
          resolved = await features.$resolveCompletionItem(handle, dto.x, state.source.token);
          if (!fresh(state) || !registry.has(handle)) return;
        }
      }
      const { path, version } = state.event;
      const edits = resolved?.[field.additionalTextEdits] ?? dto[field.additionalTextEdits];
      let selected = item;
      if (item.replace) {
        const { defaults, userLocal, workspace } = configuration;
        const mode = defaults.merge(userLocal, workspace).override(state.languageId).getValue('editor.suggest.insertMode');
        if ((mode === 'replace') !== (alternative === true)) selected = { ...item, range: item.replace };
      }
      const edit = transaction(state.text, state.event, selected, edits, snippetContext);
      // The native editor publishes the new text and caret before the ACK.
      state.phase = 'applying';
      const reply = await request({ type: 'completionEdit', session, path, version, ...edit }, state.source.token);
      if (!reply.ok || current !== state) return;
      current = undefined;
      const command = resolved?.[field.commandId] ? resolved : dto;
      const id = command[field.commandId];
      const ident = command[field.commandIdent];
      if (id) await execute(id, ident ? [ident] : command[field.commandArguments]);
    } catch (error) {
      if (!state.source.token.isCancellationRequested) throw error;
    } finally {
      release(state);
    }
  }

  return {
    complete, accept, cancel,
    execute: createCompletionApi({ features, docs, activate, providers, registry, resolvable, snippetFiles, snippetSuggestions }),
    dismiss({ session }) { if (current?.event.session === session) cancel(); },
    invalidate() { if (current && current.phase !== 'applying' && !fresh(current)) cancel(); },
    register(handle, selector, triggerCharacters, canResolve) {
      registry.set(handle, selector);
      triggers.set(handle, new Set(triggerCharacters));
      if (canResolve) resolvable.add(handle);
    },
    unregister(handle) { registry.delete(handle); triggers.delete(handle); resolvable.delete(handle); },
  };
}
