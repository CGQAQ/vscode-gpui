import { stringDiff } from 'vs/base/common/diff/diff.js';
import { EditPositions } from './text-edits.mjs';

// Code - OSS does not look for smaller changes in longer replacements.
const limit = 100000;

// Formatters often replace more text than they change. Find what is new, so
// that a cursor in the rest can stay where it is.
export function smallEdits(text, edits) {
  const positions = new EditPositions(text);
  const eol = text.includes('\r\n') ? '\r\n' : '\n';
  const spans = edits.filter(edit => edit.range && typeof edit.text === 'string').map(({ range, text: next }) => ({
    start: positions.offset(range.startLineNumber, range.startColumn),
    end: positions.offset(range.endLineNumber, range.endColumn),
    text: next.replace(/\r\n|\n|\r/g, eol),
  }));
  return spans.sort((a, b) => a.start - b.start || a.end - b.end).flatMap(span => {
    const old = text.slice(span.start, span.end);
    if (!old || !span.text || Math.max(old.length, span.text.length) > limit) return [span];
    return stringDiff(old, span.text, false).map(change => ({
      start: span.start + change.originalStart,
      end: span.start + change.originalStart + change.originalLength,
      text: span.text.slice(change.modifiedStart, change.modifiedStart + change.modifiedLength),
    }));
  });
}

// Where a cursor goes: behind text that was added in front of it or in its
// place, and at the same distance from the start of replaced text.
export function follow(offset, edits) {
  let moved = 0;
  for (const { start, end, text } of edits) {
    if (offset < start) break;
    if (offset < end) return start + moved + Math.min(offset - start, text.length);
    moved += text.length - (end - start);
  }
  return offset + moved;
}

export function trackSelection(text, selection, edits) {
  const small = smallEdits(text, edits);
  let next = text;
  for (const { start, end, text: added } of small.toReversed()) next = next.slice(0, start) + added + next.slice(end);
  const before = new EditPositions(text), after = new EditPositions(next);
  return selection.map(({ line, character }) => {
    const { lineNumber, column } = after.getPosition(follow(before.offset(line + 1, character + 1), small));
    return { line: lineNumber - 1, character: column - 1 };
  });
}
