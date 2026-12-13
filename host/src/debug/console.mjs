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

function replacement(text, cursor, candidate) {
  const { label, length = 0, selectionLength = 0 } = candidate;
  const insert = candidate.text || label;
  if (!valid(label, 512) || !label || !valid(insert, 4096) ||
      !Number.isSafeInteger(length) || length < 0 || !Number.isSafeInteger(selectionLength) || selectionLength < 0) return;
  let start = cursor - length;
  if (candidate.start !== undefined) {
    if (!Number.isSafeInteger(candidate.start) || candidate.start < 0) return;
    // initialize requests one-based columns. Some adapters give a raw
    // zero-based model offset as consumed by Code - OSS's REPL widget.
    start = Math.max(0, candidate.start - 1);
    if (candidate.start + length === cursor && length &&
      !insert.toLowerCase().startsWith(text.slice(start, cursor).toLowerCase()) &&
      insert.toLowerCase().startsWith(text.slice(candidate.start, cursor).toLowerCase())) start = candidate.start;
  }
  const end = Math.max(cursor, start + length);
  const selection = candidate.selectionStart ?? insert.length;
  if (start > cursor || !boundary(text, start) || !boundary(text, end) || /[\r\n]/.test(text.slice(start, end)) ||
      !boundary(insert, selection) || !boundary(insert, selection + selectionLength)) return;
  return { label, detail: valid(candidate.detail, 512) ? candidate.detail : '',
    type: valid(candidate.type, 32) ? candidate.type : 'property',
    insert, start: bytes(text, start), end: bytes(text, end),
    anchor: bytes(insert, selection), head: bytes(insert, selection + selectionLength) };
}

export function consoleItems({ text, offset }, targets) {
  const items = [];
  if (Array.isArray(targets)) {
    for (const candidate of targets.slice(0, 1024)) {
      if (!candidate) continue;
      const item = replacement(text, offset, candidate);
      if (item) items.push({ item, sort: valid(candidate.sortText, 512) && candidate.sortText || item.label });
      if (items.length === 100) break;
    }
  }
  return items.sort((a, b) => a.sort < b.sort ? -1 : a.sort > b.sort ? 1 : 0).map(({ item }) => item);
}
