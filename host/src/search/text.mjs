import { Script, createContext } from 'node:vm';
import { URI } from 'vs/base/common/uri.js';
import { escapeRegExpCharacters } from 'vs/base/common/strings.js';
import { DEFAULT_MAX_SEARCH_RESULTS } from 'vs/workbench/services/search/common/search.js';
import { localFiles, readText } from './files.mjs';

const maxFile = 2 * 1024 * 1024;
const maxPreviewChars = 16 * 1024 * 1024;
const bounded = (value, fallback, maximum) =>
  Number.isSafeInteger(value) && value >= 0 ? Math.min(value, maximum) : fallback;

// Store offsets only. matchAll advances even for zero-length regex matches.
// A static VM entry point limits pathological backtracking in a single file.
function offsets(text, pattern, multiline, limit) {
  const result = [];
  for (const match of text.matchAll(pattern)) {
    if (!multiline && match[0].includes('\n')) continue;
    result.push([match.index, match.index + match[0].length]);
    if (result.length >= limit) break;
  }
  return result;
}
const evaluate = new Script('offsets(text, pattern, multiline, limit)');

function compile(query) {
  if (typeof query.pattern !== 'string' || query.pattern.length > 4096) {
    throw new Error('Expected a search pattern of at most 4096 characters');
  }
  const raw = query.pattern.replace(/\r\n?/g, '\n');
  let source = query.isRegExp ? raw : escapeRegExpCharacters(raw);
  if (query.isWordMatch) source = String.raw`(?<![\p{L}\p{N}_])(?:${source})(?![\p{L}\p{N}_])`;
  const pattern = new RegExp(source, query.isCaseSensitive ? 'gmu' : 'gimu');
  const multiline = query.isMultiline || raw.includes('\n') || (query.isRegExp && raw.includes('\\n'));
  if (!query.isRegExp) return (text, limit) => offsets(text, pattern, multiline, limit);
  const context = createContext({ offsets, pattern, multiline });
  return (text, limit) => {
    context.text = text;
    context.limit = limit;
    try {
      return evaluate.runInContext(context, { timeout: 40 });
    } catch (error) {
      if (error.code === 'ERR_SCRIPT_EXECUTION_TIMEOUT') throw new Error('Workspace search regexp exceeded its time budget');
      throw error;
    } finally {
      context.text = undefined;
    }
  };
}

// ExtHostWorkspace expects zero-based lines and UTF-16 columns in both
// source and preview. Never split a surrogate pair at a preview boundary.
function clip(line, offset) {
  const end = Math.min(line.length, offset);
  return end && /[\uDC00-\uDFFF]/.test(line[end] ?? '') ? end - 1 : end;
}
function* previews(text, matches, options) {
  const lines = text.split('\n');
  const width = Math.max(1, bounded(options.previewOptions?.charsPerLine, 10000, 10000));
  const height = Math.max(1, bounded(options.previewOptions?.matchLines, 100, 100));
  const context = bounded(options.surroundingContext, 0, 20);
  let line = 0, base = 0;
  const locate = offset => {
    while (line < lines.length - 1 && offset > base + lines[line].length) {
      base += lines[line++].length + 1;
    }
    return [line, offset - base];
  };
  const ranges = matches.map(([start, end]) => {
    const [startLineNumber, startColumn] = locate(start);
    const [endLineNumber, endColumn] = locate(end);
    return { startLineNumber, startColumn, endLineNumber, endColumn };
  });
  let nextContext = 0;
  for (let index = 0; index < ranges.length; index++) {
    const { startLineNumber: first, startColumn, endLineNumber: last } = ranges[index];
    const snippet = index => lines[index].slice(0, clip(lines[index], width));
    for (let i = Math.max(nextContext, first - context); i < first; i++) {
      yield { lineNumber: i, text: snippet(i) };
    }
    // Prefer the complete match to leading context on a clipped line.
    const length = (first === last ? ranges[index].endColumn : lines[first].length) - startColumn;
    const prefix = Math.max(0, Math.min(width - length, Math.floor(width / 5)));
    const left = clip(lines[first], Math.max(0, startColumn - prefix));
    const visibleEnd = Math.min(last, first + height - 1);
    const parts = [lines[first].slice(left, clip(lines[first], left + width))];
    for (let i = first + 1; i <= visibleEnd; i++) parts.push(snippet(i));
    const rangeLocations = [];
    for (;;) {
      const source = ranges[index];
      const preview = {
        startLineNumber: 0, startColumn: source.startColumn - left,
        endLineNumber: visibleEnd - first,
        endColumn: visibleEnd < last ? parts.at(-1).length
          : Math.min(parts.at(-1).length, source.endColumn - (first === last ? left : 0)),
      };
      rangeLocations.push({ source, preview });
      const next = ranges[index + 1];
      if (first !== last || next?.endLineNumber !== last || next.endColumn > left + parts[0].length) break;
      index++;
    }
    yield { previewText: parts.join('\n') || '\n', rangeLocations };
    nextContext = last + 1;
    const end = Math.min(lines.length, ranges[index + 1]?.startLineNumber ?? Infinity, last + 1 + context);
    while (nextContext < end) {
      yield { lineNumber: nextContext, text: snippet(nextContext) };
      nextContext++;
    }
  }
}

export function textSearch({ workspace, configuration, docs, ext }) {
  // findTextInFiles2 sends one RPC per include pattern with the same request
  // ID. Share limits and deduplicate resources only within that request.
  const active = new Map();
  return async (query, folder, options, requestId, token) => {
    if (query.pattern === '' || token.isCancellationRequested) return { limitHit: false };
    const find = compile(query);
    if (!active.has(requestId)) active.set(requestId, {
      pending: 0, seen: new Set(), dirty: docs.dirtyFiles(), previewBudget: maxPreviewChars,
      remaining: bounded(options.maxResults, DEFAULT_MAX_SEARCH_RESULTS, 50000),
    });
    const state = active.get(requestId);
    state.pending++;
    try {
      for await (const file of localFiles(workspace, configuration, folder, options, token, state.dirty)) {
        if (state.stopped) return { limitHit: true };
        if (state.seen.has(file.path)) continue;
        state.seen.add(file.path);
        const content = state.dirty.get(file.path) ?? await readText(file.target, file.encoding, maxFile);
        if (token.isCancellationRequested) break;
        if (content == null || content.length > maxFile) continue;
        const text = content.replace(/\r\n?/g, '\n');
        const hits = find(text, state.remaining + 1);
        if (!hits.length) continue;
        const limitHit = hits.length > state.remaining;
        if (limitHit) {
          hits.pop();
          state.stopped = true;
        }
        state.remaining -= hits.length;
        const resource = URI.file(file.path);
        const send = results => ext.ExtHostWorkspace.$handleTextSearchResult({ resource, results }, requestId);
        let batch = [], size = 0;
        for (const result of previews(text, hits, options)) {
          const cost = (result.previewText ?? result.text).length;
          if (cost > state.previewBudget) {
            state.stopped = true;
            if (batch.length) await send(batch);
            return { limitHit: true };
          }
          state.previewBudget -= cost;
          batch.push(result);
          size += cost;
          if (batch.length >= 64 || size >= 65536) {
            await send(batch);
            if (token.isCancellationRequested) break;
            batch = [];
            size = 0;
          }
        }
        if (token.isCancellationRequested) break;
        if (batch.length) await send(batch);
        if (limitHit) return { limitHit: true };
      }
      return { limitHit: false };
    } finally {
      if (--state.pending === 0) active.delete(requestId);
    }
  };
}
