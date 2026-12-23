import { stringDiff } from 'vs/base/common/diff/diff.js';
import { Range } from 'vs/editor/common/core/range.js';
import { PositionOffsetTransformer } from 'vs/editor/common/core/text/positionToOffset.js';

// Code - OSS does not look for smaller changes in longer replacements.
const limit = 100000;

const lf = text => text.replace(/\r\n|\r/g, '\n');
// Every carriage return that an editor sees is part of a line break. Count
// them once for all edits.
function offsets(source) {
  const returns = [];
  for (let at = source.indexOf('\r'); at >= 0; at = source.indexOf('\r', at + 1)) returns.push(at);
  return at => {
    let first = 0, last = returns.length;
    while (first < last) {
      const middle = (first + last) >> 1;
      if (returns[middle] < at) first = middle + 1;
      else last = middle;
    }
    return at - first;
  };
}

// Formatters often replace more text than they change. Find what is new, so
// that a cursor in the rest can stay where it is.
function smaller(text, spans) {
  const joined = [];
  for (const span of spans) {
    const last = joined.at(-1);
    if (last?.end === span.start) {
      last.end = span.end;
      last.text += span.text;
    } else joined.push({ ...span });
  }
  return joined.flatMap(span => {
    const old = text.slice(span.start, span.end);
    if (old === span.text) return [];
    if (Math.max(old.length, span.text.length) > limit) return [span];
    return stringDiff(old, span.text, false).map(change => ({
      start: span.start + change.originalStart,
      end: span.start + change.originalStart + change.originalLength,
      text: span.text.slice(change.modifiedStart, change.modifiedStart + change.modifiedLength),
    }));
  });
}

// What the workbench needs to move cursors with their text: sorted
// replacements in a text whose lines end with a line feed. Unlike an
// extension's own edit, a formatter that replaces the whole text leaves
// cursors at their distance from the start.
export function trackedSpans(source, edits, { minimal = false, format = false } = {}) {
  const text = lf(source), offset = offsets(source);
  let spans = edits.map(({ start, end, text, forceMoveMarkers }) => ({
    start: offset(start), end: offset(end), text: lf(text), stays: forceMoveMarkers === false,
  }));
  if (minimal) spans = smaller(text, spans);
  if (format && spans.length === 1 && spans[0].start === 0 && spans[0].end === text.length) spans[0].stays = true;
  return spans.map(({ start, end, text, stays }) => ({ start, end, length: text.length, ...stays && { stays } }));
}

// Find offsets that count every line break once, from the first to the last.
function places(text) {
  if (!text.includes('\r')) return at => at;
  let real = 0, seen = 0;
  return at => {
    for (;;) {
      const next = text.indexOf('\r', real);
      if (next < 0 || seen + next - real >= at) return real + at - seen;
      seen += next - real + 1;
      real = next + 2;
    }
  };
}

// Describe the edits of the workbench as Code - OSS does, from the last to
// the first. Without edits that lead from one text to the other, there is
// nothing to describe.
export function describedChanges(before, after, spans) {
  if (!spans?.length || before === after) return;
  const from = places(before), to = places(after), positions = new PositionOffsetTransformer(before);
  const changes = [];
  let last = 0, lastNew = 0, shift = 0;
  for (const { start, end, length } of spans) {
    const first = from(start), added = to(start + shift), stop = from(end);
    shift += length - (end - start);
    const addedEnd = to(end + shift);
    if (first < last || stop < first || before.slice(last, first) !== after.slice(lastNew, added)) return;
    changes.push({
      range: Range.fromPositions(positions.getPosition(first), positions.getPosition(stop)),
      rangeOffset: first, rangeLength: stop - first, text: after.slice(added, addedEnd),
    });
    [last, lastNew] = [stop, addedEnd];
  }
  return before.slice(last) === after.slice(lastNew) ? changes.reverse() : undefined;
}
