import { combineTokens } from './textmate.mjs';
import { editorQueries } from './editor-queries.mjs';
import { CancellationToken } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { Range } from 'vs/editor/common/core/range.js';
import { decodeSemanticTokensDto } from 'vs/editor/common/services/semanticTokensDto.js';
import { EditPositions } from './text-edits.mjs';
import { changeTokens, tokenBaselines } from './token-baselines.mjs';
import { createTokenStyles } from './token-styles.mjs';
import { documentSettings } from './settings.mjs';
import { resourceOf } from './texts.mjs';
import { partOfResults } from './search-result.mjs';

const api = new Set([
  '_provideDocumentSemanticTokensLegend', '_provideDocumentSemanticTokens',
  '_provideDocumentRangeSemanticTokensLegend', '_provideDocumentRangeSemanticTokens',
]);
const maxTokens = 100_000;

function nativeTokens({ legend, data }, positions, range, look) {
  const names = legend.tokenTypes.slice(0, 1024).map(name =>
    typeof name === 'string' && name.length <= 128 && name.isWellFormed() && !name.startsWith('@tm/') && !/[\u0000-\u001f]/.test(name)
      ? name : '');
  const result = [], shown = [], numbers = new Map();
  // Tokens that look the same share a name.
  function numberOf(type, flags) {
    const key = type + ' ' + flags;
    if (!numbers.has(key)) {
      const name = look(names[type], (legend.tokenModifiers ?? []).filter((_, bit) => flags & 1 << bit));
      const at = shown.indexOf(name);
      numbers.set(key, at < 0 ? shown.push(name) - 1 : at);
    }
    return numbers.get(key);
  }
  // Input deltas always refer to the previous *input* token. Recompute
  // the output deltas when a malformed, overlapping or out-of-range token
  // was skipped so it cannot shift later highlights.
  let line = 0, column = 0, lastLine = 0, lastColumn = 0, lastEnd = 0;
  for (let i = 0; i + 4 < data.length && i < maxTokens * 5; i += 5) {
    line += data[i];
    if (line + 1 > range.endLineNumber) break;
    column = (data[i] ? 0 : column) + data[i + 1];
    const length = data[i + 2], type = data[i + 3], end = column + length;
    if (!length || !names[type] || (line === lastLine && column < lastEnd) ||
        line + 1 < range.startLineNumber || (line + 1 === range.startLineNumber && column + 1 < range.startColumn) ||
        (line + 1 === range.endLineNumber && end + 1 > range.endColumn) ||
        end > positions.getLineLength(line + 1)) continue;
    try {
      positions.offset(line + 1, column + 1);
      positions.offset(line + 1, end + 1);
    } catch { continue; } // Never split a UTF-16 surrogate pair.
    result.push(line - lastLine, line === lastLine ? column - lastColumn : column, length, numberOf(type, data[i + 4]), data[i + 4]);
    lastLine = line;
    lastColumn = column;
    lastEnd = end;
  }
  return { legend: shown, data: result };
}

/** The token that covers a UTF-16 position of an encoded document. */
export function tokenAt({ data }, line, character) {
  let row = 0, column = 0;
  for (let i = 0; i + 4 < data.length; i += 5) {
    row += data[i];
    if (row > line) return;
    column = (data[i] ? 0 : column) + data[i + 1];
    const end = column + data[i + 2];
    if (row === line && column <= character && character < end) {
      return { start: column, end, type: data[i + 3], flags: data[i + 4] };
    }
  }
}

export function createSemanticTokens({ ext, docs, activate, providers, send, configuration, grammars }) {
  const features = ext.ExtHostLanguageFeatures;
  const full = new Map(), ranged = new Map(), legends = new Map(), events = new Map();
  const queries = editorQueries(docs, send);
  const { fresh, cancel, invalidate, dismiss } = queries;

  const release = (handle, id) => features.$releaseDocumentSemanticTokens(handle, id).catch(console.warn);
  const baselines = tokenBaselines(release);
  const styles = createTokenStyles();
  const look = doc => (type, modifiers) => styles.name(type, modifiers, doc.languageId);
  function enabled(doc) {
    const value = documentSettings(configuration, doc).getValue('editor.semanticHighlighting.enabled');
    return typeof value === 'boolean' ? value : styles.highlighting;
  }
  // Unless a setting says so, the theme decides about semantic colors.
  function setTheme(theme, rules) {
    const changed = styles.setTheme(theme);
    return grammars.setTheme(rules, theme.rules) || changed;
  }

  const notify = () => send({ type: 'refreshSemanticTokens', enabled: grammars.enabled || legends.size > 0 });
  if (grammars.enabled) notify();
  function refresh() {
    cancel();
    notify();
  }

  function register(registry) {
    return (handle, selector, legend, eventHandle) => {
      if (!Array.isArray(legend?.tokenTypes)) return;
      registry.set(handle, selector);
      legends.set(handle, legend);
      if (eventHandle != null) events.set(eventHandle, handle);
      notify(); // A provider may be registered during a pending query's activation.
    };
  }

  function changed(eventHandle) {
    if (events.has(eventHandle)) refresh();
  }

  async function query(doc, range, token, { rangeOnly, legendOnly, positions, editor } = {}) {
    await activate('onLanguage:' + doc.languageId);
    const current = () => !token.isCancellationRequested && fresh(doc);
    if (!current()) return;
    // Range commands never consult whole-document providers. Document commands
    // fall back to querying the entire range if no full provider matches.
    const matches = rangeOnly ? [] : providers(full, doc);
    const handles = matches.length ? matches : providers(ranged, doc);
    if (!handles.length) return;
    // Avoid building a line index for open files without a matching provider.
    if (positions) {
      try {
        positions.offset(range.startLineNumber, range.startColumn);
        positions.offset(range.endLineNumber, range.endColumn);
      } catch { return; }
    }
    if (legendOnly && (matches.length || !range || handles.length === 1)) {
      return { legend: legends.get(handles[0]) };
    }
    const uri = resourceOf(doc.path);
    if (!matches.length) range ??= new EditPositions(doc.text).textLength.toRange();
    for (const handle of handles) {
      if (!current()) return;
      if (!legends.has(handle)) continue;
      try {
        // Only editors ask for changes. Extensions get everything.
        const before = editor && matches.length ? baselines.take(handle, doc.path) : undefined;
        const buffer = matches.length
          ? await features.$provideDocumentSemanticTokens(handle, uri, before?.id ?? 0, token)
          : await features.$provideDocumentRangeSemanticTokens(handle, uri, range, token);
        if (!buffer) continue;
        const dto = decodeSemanticTokensDto(buffer);
        const data = dto.type === 'full' ? dto.data : before && changeTokens(before.data, dto.deltas);
        if (!legends.has(handle)) continue;
        if (matches.length && dto.id) {
          if (editor && data) baselines.keep(handle, doc.path, dto.id, data);
          else release(handle, dto.id);
        }
        if (!data) console.warn('A provider of semantic tokens changes some that do not exist.');
        else if (current()) return { legend: legends.get(handle), buffer, data };
      } catch (error) {
        if (!token.isCancellationRequested) console.warn(error);
      }
    }
    if (legendOnly && current()) return { legend: legends.get(handles[0]) };
  }

  /** What an extension says about one place, and the name of its color. */
  async function inspect(doc, line, character) {
    const positions = new EditPositions(doc.text);
    const range = new Range(line + 1, 1, line + 1, positions.getLineLength(line + 1) + 1);
    const [result, rows] = await Promise.all([
      enabled(doc) ? query(doc, range, CancellationToken.None) : undefined,
      grammars.tokenize(doc.languageId, doc.text),
    ]);
    const shown = combineTokens(rows, result && nativeTokens(result, positions, range, look(doc)), range);
    const color = shown && tokenAt(shown, line, character);
    const token = result && tokenAt(result, line, character);
    const { tokenTypes, tokenModifiers } = result?.legend ?? {};
    return {
      color: color && shown.legend[color.type],
      semantic: token && {
        start: token.start, end: token.end,
        kind: tokenTypes[token.type] || 'not in legend (ignored)',
        modifiers: (tokenModifiers ?? []).filter((_, bit) => token.flags & 1 << bit),
      },
    };
  }

  function request({ session, path, version, start, end, view }) {
    const reply = { type: 'semanticTokens', session, path, version, legend: [], data: [] };
    return queries.request(reply, async (doc, token) => {
      if (!start || !end || start.line > end.line ||
          (start.line === end.line && start.character >= end.character)) return;
      const positions = new EditPositions(doc.text);
      const range = new Range(start.line + 1, start.character + 1, end.line + 1, end.character + 1);
      try {
        positions.offset(range.startLineNumber, range.startColumn);
        positions.offset(range.endLineNumber, range.endColumn);
      } catch { return; }
      const part = doc.languageId === 'search-result' ? partOfResults(doc.text, start.line, end.line) : undefined;
      const [result, found] = await Promise.all([
        enabled(doc) ? query(doc, range, token, { editor: true }) : undefined,
        grammars.tokenize(doc.languageId, part?.text ?? doc.text, token,
          documentSettings(configuration, doc).getValue('editor.maxTokenizationLineLength')),
      ]);
      const rows = part ? part.rows(found) : found;
      if (!token.isCancellationRequested && fresh(doc)) {
        return combineTokens(rows, result && nativeTokens(result, positions, range, look(doc)), range);
      }
    }, view);
  }

  return {
    services: {
      $registerDocumentSemanticTokensProvider: register(full),
      $registerDocumentRangeSemanticTokensProvider: register(ranged),
      $emitDocumentSemanticTokensEvent: changed,
      $emitDocumentRangeSemanticTokensEvent: changed,
    },
    unregister(handle) {
      if (!legends.delete(handle)) return;
      full.delete(handle);
      baselines.forget(handle);
      ranged.delete(handle);
      for (const [event, owner] of events) if (owner === handle) events.delete(event);
      refresh();
    },
    request, inspect, cancel, refresh, api, setTheme,
    dismiss, invalidate,
    async execute(id, resource, range) {
      const uri = URI.revive(resource);
      const doc = docs.at(uri);
      if (!doc || !api.has(id)) return;
      const rangeOnly = id.includes('Range'), legendOnly = id.endsWith('Legend');
      if (rangeOnly && (!legendOnly || range != null) && !Range.isIRange(range)) return;
      const result = await query(doc, range, CancellationToken.None, { rangeOnly, legendOnly });
      // Code OSS converts the original VSBuffer back into vscode.SemanticTokens
      // including the unmodified Uint32Array and all modifier bits.
      return legendOnly ? result?.legend : result?.buffer;
    },
  };
}
