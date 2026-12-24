import { raceCancellation, raceTimeout } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { Range } from 'vs/editor/common/core/range.js';
import { StandardTokenType } from 'vs/editor/common/encodedTokenAttributes.js';
import { URI } from 'vs/base/common/uri.js';

// Bound extension data and automatic DAP work independently of regular
// language inlays. A provider can return the same expression on many lines.
const maxSegments = 1000;
const maxEvaluations = 64;
const maxScopes = 16;

function scopeRange(scope) {
  const { line, column, endLine, endColumn } = scope;
  if (line && column && endLine && endColumn) return new Range(line, column, endLine, endColumn);
}

// Same scope precedence as the Code - OSS stack frame. Prefer the narrowest
// containing range when the adapter provides location information.
export function inlineScopes(scopes, frame) {
  const available = scopes.filter(s => !s.expensive && s.variablesReference > 0);
  const here = new Range(frame.line, frame.column, frame.endLine ?? frame.line, frame.endColumn ?? frame.column);
  const containing = available.filter(s => scopeRange(s)?.containsRange(here))
    .sort((a, b) => (a.endLine - a.line) - (b.endLine - b.line));
  return (containing.length ? containing : available).slice(0, maxScopes);
}

function lineText(positions, lineNumber) {
  const start = positions.offset(lineNumber, 1);
  return positions.text.slice(start, start + positions.getLineLength(lineNumber));
}

/** Words in comments and texts are not variables. Without an answer all words count. */
async function onlyCode(segments, kinds) {
  const places = segments.map(({ line, column }) => ({ line: line - 1, character: column - 1 }));
  const found = places.length ? await raceTimeout(kinds(places), 1000).catch(() => {}) : undefined;
  return found?.length === segments.length ? segments.filter((_, i) => found[i] === StandardTokenType.Other) : segments;
}

// The explicit "on" setting permits plain-name matching without a language
// provider. Never send editor text to evaluate in this fallback.
function fallback(positions, range, frame, scopes) {
  const segments = [];
  const visible = scopes.map(({ scope, variables }) => ({
    from: scope.line ?? 1,
    names: new Map(variables.slice(0, 100).map(v => [v.name, v.value])),
  }));
  for (let line = range.startLineNumber; line <= Math.min(frame.line, range.endLineNumber); line++) {
    if (positions.getLineLength(line) > 500) continue;
    for (const match of lineText(positions, line).matchAll(/[$\p{ID_Continue}]+/gu)) {
      const name = match[0];
      const value = visible.find(s => line >= s.from && s.names.has(name))?.names.get(name);
      if (typeof value === 'string') segments.push({ line, column: match.index + 1, text: name + ' = ' + value });
      if (segments.length >= maxSegments) return segments;
    }
  }
  return segments;
}

async function supplied(positions, range, frame, token, items) {
  const segments = [];
  const expressions = new Map();
  let scopes;
  for (const item of items) {
    if (token.isCancellationRequested) return [];
    const location = item?.range;
    if (!Range.isIRange(location) || !range.containsRange(location)) continue;
    const { startLineNumber: line, startColumn: column, endLineNumber, endColumn } = location;
    let start, end;
    try {
      start = positions.offset(line, column);
      end = positions.offset(endLineNumber, endColumn);
    } catch { continue; }
    if (end < start) continue;
    if (item.type === 'text' && typeof item.text === 'string') {
      segments.push({ line, column, text: item.text });
      continue;
    }
    if (item.type !== 'variable' && item.type !== 'expression') continue;
    const source = line === endLineNumber && end - start <= 1024 ? positions.text.slice(start, end) : undefined;
    const name = (item.type === 'variable' ? item.variableName : item.expression) || source;
    if (typeof name !== 'string' || !name.trim() || name.length > 1024 || /[\u0000\r\n]/.test(name)) continue;
    if (item.type === 'variable') {
      scopes ??= await frame.scopes(token);
      const key = item.caseSensitiveLookup ? name : name.toLowerCase();
      for (const { variables } of scopes) {
        const found = variables.find(v => typeof v.name === 'string' &&
          (item.caseSensitiveLookup ? v.name : v.name.toLowerCase()) === key);
        if (typeof found?.value === 'string') {
          segments.push({ line, column, text: name + ' = ' + found.value });
          break;
        }
      }
    } else {
      if (!expressions.has(name) && expressions.size >= maxEvaluations) continue;
      if (!expressions.has(name)) expressions.set(name, undefined);
      segments.push({ line, column, name });
    }
  }

  // Resolve at most four distinct expressions concurrently. A rejected
  // evaluation does not suppress the remaining labels.
  const pending = expressions.keys();
  async function worker() {
    for (const name of pending) {
      if (token.isCancellationRequested) return;
      const reply = await frame.evaluate(name, token).catch(() => undefined);
      if (typeof reply?.result === 'string') expressions.set(name, reply.result);
    }
  }
  await Promise.all(Array.from({ length: Math.min(expressions.size, 4) }, worker));
  for (const segment of segments) {
    if (!segment.name) continue;
    const value = expressions.get(segment.name);
    if (value !== undefined) segment.text = segment.name + ' = ' + value;
  }
  return segments;
}

function hints(segments, positions) {
  const lines = new Map();
  for (const { line, text } of segments.sort((a, b) => a.line - b.line || a.column - b.column)) {
    if (!text) continue;
    if (!lines.has(line)) lines.set(line, new Set());
    lines.get(line).add(text.slice(0, 256));
  }
  return [...lines].map(([lineNumber, labels]) => ({
    position: { lineNumber, column: positions.getLineLength(lineNumber) + 1 },
    label: [...labels].join(', '), paddingLeft: true,
  }));
}

export async function inlineHints({ doc, range, positions, frame, parent, handles, features, kinds }) {
  try {
    positions.offset(range.startLineNumber, range.startColumn);
    positions.offset(range.endLineNumber, range.endColumn);
  } catch { return []; }
  const source = new CancellationTokenSource(parent);
  const token = source.token;
  const collect = async () => {
    if (!handles.length) {
      const scopes = await frame.scopes(token);
      if (!scopes.length || token.isCancellationRequested) return [];
      return onlyCode(fallback(positions, range, frame, scopes), kinds);
    }
    const uri = URI.file(doc.path);
    // DebugEditorContribution converts the frame columns to this API's
    // stoppedLocation by adding one before the extension-host conversion.
    const context = {
      frameId: frame.id,
      stoppedLocation: new Range(frame.line, frame.column + 1, frame.endLine ?? frame.line,
        (frame.endColumn ?? frame.column) + 1),
    };
    const results = await Promise.allSettled(handles.reverse().map(handle =>
      features.$provideInlineValues(handle, uri, range, context, token)));
    const items = [];
    for (const result of results) {
      if (result.status === 'fulfilled' && Array.isArray(result.value)) {
        items.push(...result.value.slice(0, maxSegments - items.length));
      }
    }
    return supplied(positions, range, frame, token, items);
  };
  try {
    const segments = await raceTimeout(raceCancellation(collect(), token), 3000, () => source.cancel());
    return segments && frame.current() && !token.isCancellationRequested ? hints(segments, positions) : [];
  } finally {
    source.dispose();
  }
}
