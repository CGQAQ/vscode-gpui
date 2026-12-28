import { Script, createContext } from 'node:vm';
import { URI } from 'vs/base/common/uri.js';
import { escapeRegExpCharacters } from 'vs/base/common/strings.js';
import { isMultilineRegexSource } from 'vs/editor/common/model/textModelSearch.js';
import { DEFAULT_MAX_SEARCH_RESULTS } from 'vs/workbench/services/search/common/search.js';
import { localFiles, readText } from './files.mjs';

const maxFile = 64 * 1024 * 1024;
const maxPreviewChars = 16 * 1024 * 1024;
const bounded = (value, fallback, maximum) =>
  Number.isSafeInteger(value) && value >= 0 ? Math.min(value, maximum) : fallback;

// Store offsets only. Reuse the same global regex across lines and files.
// A static VM entry point limits pathological backtracking in a single file.
function offsets(text, pattern, byLine, limit) {
  const result = [];
  // A whole-buffer match can consume the next line even if the result is
  // discarded. Lookarounds must also stay within a single line.
  let base = 0;
  pattern.lastIndex = 0;
  for (;;) {
    const end = byLine ? text.indexOf('\n', base) : -1;
    const line = end < 0 ? text.slice(base) : text.slice(base, end);
    let match;
    while ((match = pattern.exec(line))) {
      const start = base + match.index;
      result.push([start, start + match[0].length]);
      if (result.length >= limit) return result;
      // Empty matches advance by one Unicode code point, just as matchAll does.
      if (!match[0].length) pattern.lastIndex += line.codePointAt(match.index) > 0xffff ? 2 : 1;
    }
    if (end < 0) return result;
    base = end + 1;
  }
}
const evaluate = new Script('offsets(text, pattern, byLine, limit)');

function compile(query) {
  if (typeof query.pattern !== 'string' || query.pattern.length > 4096) {
    throw new Error('Expected a search pattern of at most 4096 characters');
  }
  const raw = query.pattern.replace(/\r\n?/g, '\n');
  let source = query.isRegExp ? raw : escapeRegExpCharacters(raw);
  if (query.isWordMatch) source = String.raw`(?<![\p{L}\p{N}_])(?:${source})(?![\p{L}\p{N}_])`;
  const pattern = new RegExp(source, query.isCaseSensitive ? 'gmu' : 'gimu');
  if (!query.isRegExp) return (text, limit) => offsets(text, pattern, false, limit);
  const byLine = !query.isMultiline && !isMultilineRegexSource(raw);
  const context = createContext({ offsets, pattern, byLine });
  return (text, limit) => {
    context.text = text;
    context.limit = limit;
    try {
      // Longer texts have more time.
      return evaluate.runInContext(context, { timeout: 40 * Math.ceil((text.length + 1) / (2 * 1024 * 1024)) });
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
function clip(line, offset, direction = -1) {
  const end = Math.min(line.length, offset);
  return end && /[\uD800-\uDBFF]/.test(line[end - 1]) && /[\uDC00-\uDFFF]/.test(line[end] ?? '')
    ? end + direction : end;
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
    // Trim a split leading pair inward so it cannot displace the end of the match.
    const left = clip(lines[first], Math.max(0, startColumn - prefix), 1);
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

// So many files are read at the same time. The results keep their order.
const ahead = 8;
async function* withText(files, read) {
  const waiting = [];
  const next = async () => {
    const { file, content } = waiting.shift();
    return { file, content: await content };
  };
  for await (const file of files) {
    waiting.push({ file, content: read(file) });
    if (waiting.length >= ahead) yield await next();
  }
  while (waiting.length) yield await next();
}

export function textSearch({ workspace, configuration, docs, ext }) {
  // findTextInFiles2 sends one RPC per include pattern with the same request
  // ID. Share limits and deduplicate resources only within that request.
  const active = new Map();
  return async (query, folder, options, requestId, token) => {
    if (query.pattern === '' || token.isCancellationRequested) return { limitHit: false };
    const find = compile(query);
    if (!active.has(requestId)) active.set(requestId, {
      pending: 0, seen: new Set(), buffers: docs.openFiles(), previewBudget: maxPreviewChars,
      remaining: bounded(options.maxResults, DEFAULT_MAX_SEARCH_RESULTS, 50000),
    });
    const state = active.get(requestId);
    // An extension learns that something is missing.
    let missing = false;
    state.pending++;
    try {
      const read = async ({ path, target, encoding }) => {
        if (state.stopped || state.seen.has(path)) return;
        state.seen.add(path);
        return state.buffers.get(path) ?? state.buffers.get(target)
          ?? await readText(target, encoding, maxFile, options.fileEncoding, () => { missing = true; });
      };
      const files = localFiles(workspace, configuration, folder, options, token, state.buffers);
      for await (const { file, content } of withText(files, read)) {
        if (state.stopped) return { limitHit: true };
        if (token.isCancellationRequested) break;
        if (content == null) continue;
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
      return { limitHit: missing };
    } finally {
      if (--state.pending === 0) active.delete(requestId);
    }
  };
}
