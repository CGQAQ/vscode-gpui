import { URI } from 'vs/base/common/uri.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { PositionOffsetTransformer } from 'vs/editor/common/core/text/positionToOffset.js';
import { SnippetParser } from 'vs/editor/contrib/snippet/browser/snippetParser.js';
import { CompletionItemInsertTextRule, CompletionTriggerKind } from 'vs/editor/common/languages.js';
import { ISuggestDataDtoField as field, ISuggestResultDtoField as list } from 'vs/workbench/api/common/extHost.protocol.js';

const limit = 2000;
const start = { line: 0, character: 0 };
const equal = (a, b) => a.line === b.line && a.character === b.character;
const position = (line, column) => ({ line: line - 1, character: column - 1 });

function insertion({ dto, range, label }) {
  let insertText = dto[field.insertText] ?? label;
  if (dto[field.insertTextRules] & CompletionItemInsertTextRule.InsertAsSnippet) {
    insertText = SnippetParser.asInsertText(insertText);
  }
  return {
    insertText, start: position(range.startLineNumber, range.startColumn),
    end: position(range.endLineNumber, range.endColumn),
  };
}

// Validate the whole transaction before handing it to the native editor.
// Code - OSS's offset transformer ordinarily clamps out-of-bounds positions.
function transaction(source, caret, item, additional = []) {
  const positions = new PositionOffsetTransformer(source);
  const newline = source.includes('\r\n') ? '\r\n' : '\n';
  const offset = (lineNumber, column) => {
    if (Number.isInteger(lineNumber) && Number.isInteger(column) && column > 0 &&
        column <= positions.getLineLength(lineNumber) + 1) {
      const index = positions.getOffset({ lineNumber, column });
      if (!/[\uDC00-\uDFFF]/.test(source[index])) return index;
    }
    throw new Error('Invalid UTF-16 completion position');
  };
  const { range } = item;
  if (range.startLineNumber !== caret.line + 1 || range.endLineNumber !== caret.line + 1 ||
      range.startColumn > caret.character + 1 || range.endColumn < caret.character + 1) {
    throw new Error('Completion range does not contain the cursor');
  }
  if (additional.length > limit) throw new Error('Too many completion edits');
  const primary = { range, text: insertion(item).insertText };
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
  let text = '', cursor = 0, final, lastInsertion;
  for (const edit of edits) {
    if (edit.start < cursor || edit.end < edit.start || edit.end === lastInsertion) {
      throw new Error('Overlapping or invalid completion edits');
    }
    text += source.slice(cursor, edit.start) + edit.text;
    if (edit.primary) final = text.length;
    if (edit.start === edit.end) lastInsertion = edit.start;
    cursor = edit.end;
  }
  text += source.slice(cursor);
  if (Buffer.byteLength(text) > 16 * 1024 * 1024) throw new Error('Completion result is too large');
  const { lineNumber, column } = new PositionOffsetTransformer(text).getPosition(final);
  return { text, position: position(lineNumber, column) };
}

export function createCompletions({ ext, docs, active, activate, providers, request, send, execute }) {
  const features = ext.ExtHostLanguageFeatures;
  const registry = new Map();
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
      await activate('onLanguage:' + doc.languageId);
      const pos = { lineNumber: position.line + 1, column: position.character + 1 };
      const items = [];
      for (const handle of providers(registry, doc)) {
        if (!fresh(state)) return;
        let result;
        try {
          result = await features.$provideCompletionItems(handle, URI.file(path), pos,
            { triggerKind: CompletionTriggerKind.Invoke }, state.source.token);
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
          const item = { handle, dto, label, range: ranges.insert ?? ranges };
          if (session == null) {
            items.push({ label, detail, ...insertion(item) });
          } else {
            state.items.push(item);
            items.push({
              label: label.slice(0, 512).toWellFormed(),
              detail: typeof detail === 'string' ? detail.slice(0, 1024).toWellFormed() : undefined,
            });
            if (items.length === limit) break;
          }
        }
        if (state.items.length === limit) break;
      }
      if (!fresh(state)) return;
      send({ type: 'completions', session, path, version, items });
      if (state.items.length) state.phase = 'ready';
    } finally {
      if (state.phase !== 'ready') release(state);
    }
  }

  async function accept({ session, index }) {
    const state = current;
    if (!state || session !== state.event.session || state.phase !== 'ready') return;
    state.phase = 'resolving';
    try {
      if (!fresh(state) || !Number.isInteger(index) || !state.items[index]) return;
      const item = state.items[index];
      const { handle, dto } = item;
      if (!registry.has(handle)) return;
      const resolved = resolvable.has(handle) && dto.x
        ? await features.$resolveCompletionItem(handle, dto.x, state.source.token) : undefined;
      if (!fresh(state) || !registry.has(handle)) return;
      const { path, version, position } = state.event;
      const edits = resolved?.[field.additionalTextEdits] ?? dto[field.additionalTextEdits];
      const edit = transaction(state.text, position, item, edits);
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
    dismiss({ session }) { if (current?.event.session === session) cancel(); },
    invalidate() { if (current && current.phase !== 'applying' && !fresh(current)) cancel(); },
    register(handle, selector, _triggerCharacters, canResolve) {
      registry.set(handle, selector);
      if (canResolve) resolvable.add(handle);
    },
    unregister(handle) { registry.delete(handle); resolvable.delete(handle); },
  };
}
