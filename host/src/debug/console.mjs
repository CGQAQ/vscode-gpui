import { fuzzyScoreGracefulAggressive } from 'vs/base/common/filters.js';

// Debug adapters speak UTF-16. Resolve edits against the exact input sent
// with the request, then hand the GPUI input UTF-8 byte ranges.
function boundary(text, offset) {
  return Number.isSafeInteger(offset) && offset >= 0 && offset <= text.length &&
    !(offset > 0 && offset < text.length && text.charCodeAt(offset) >= 0xdc00 && text.charCodeAt(offset) <= 0xdfff);
}
const bytes = (text, offset) => Buffer.byteLength(text.slice(0, offset));
const valid = (value, length) => typeof value === 'string' && value.length <= length &&
  value.isWellFormed() && !/[\r\n\0]/.test(value);

export function completionArgs({ text, offset }, frameId) {
  if (typeof text !== 'string' || text.length > 8192 || text.includes('\0') ||
      !text.isWellFormed() || !boundary(text, offset)) return;
  const lines = text.slice(0, offset).split('\n');
  return { text, column: lines.at(-1).length + 1, line: lines.length, frameId };
}

export function consoleTriggers(capabilities) {
  if (capabilities.supportsCompletionsRequest !== true) return;
  const triggers = capabilities.completionTriggerCharacters;
  return Array.isArray(triggers) ? triggers.slice(0, 64).filter(t => valid(t, 16) && t) : ['.'];
}

/** The offsets that a suggestion replaces, by the rules of Code - OSS: `start` counts from 0 in the whole text. */
function rangeOf(text, cursor, start, length) {
  if (typeof start !== 'number') {
    const line = text.slice(0, cursor).lastIndexOf('\n') + 1;
    return [Math.max(line, cursor - length), cursor];
  }
  const inside = offset => Math.min(offset, text.length);
  return [inside(start), Math.max(cursor, inside(start + length))];
}

function replacement(text, cursor, candidate) {
  const { label, length = 0, selectionLength = 0 } = candidate;
  const insert = candidate.text || label;
  if (!valid(label, 512) || !label || !valid(insert, 4096) ||
      !Number.isSafeInteger(length) || length < 0 || !Number.isSafeInteger(selectionLength) || selectionLength < 0) return;
  if (candidate.start !== undefined && (!Number.isSafeInteger(candidate.start) || candidate.start < 0)) return;
  const [start, end] = rangeOf(text, cursor, candidate.start, length);
  const selection = candidate.selectionStart ?? insert.length;
  if (start > cursor || !boundary(text, start) || !boundary(text, end) || /[\r\n]/.test(text.slice(start, end)) ||
      !boundary(insert, selection) || !boundary(insert, selection + selectionLength)) return;
  return { label, detail: valid(candidate.detail, 512) ? candidate.detail : '',
    type: valid(candidate.type, 32) ? candidate.type : 'property',
    insert, start: bytes(text, start), end: bytes(text, end),
    anchor: bytes(insert, selection), head: bytes(insert, selection + selectionLength) };
}

/** How well a suggestion fits what is already there, or nothing if it doesn't. */
function score(text, cursor, { start, length, label }) {
  const [from, to] = rangeOf(text, cursor, start, length ?? 0);
  const word = text.slice(from, cursor), at = word.search(/[^ \t]/);
  if (at < 0) return 0;
  // A range that the debugger names is part of the suggestion already.
  const all = start && length ? text.slice(from, start + length) + label : label;
  return fuzzyScoreGracefulAggressive(word, word.toLowerCase(), at, all, all.toLowerCase(), 0)?.[0];
}

const order = (a, b) => a < b ? -1 : a > b ? 1 : 0;

export function consoleItems({ text, offset }, targets) {
  const items = [];
  for (const candidate of Array.isArray(targets) ? targets.slice(0, 1024) : []) {
    const item = candidate && replacement(text, offset, candidate);
    const fits = item && score(text, offset, candidate);
    if (fits === undefined || !item) continue;
    items.push({ item, fits, sort: (valid(candidate.sortText, 512) && candidate.sortText || item.label).toLowerCase() });
  }
  items.sort((a, b) => b.fits - a.fits || order(a.sort, b.sort) || order(a.item.label, b.item.label));
  return items.slice(0, 100).map(({ item }) => item);
}
