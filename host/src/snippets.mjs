import { Placeholder, SnippetParser } from 'vs/editor/contrib/snippet/browser/snippetParser.js';

// Parse in the LF coordinate space of the GPUI editor. The upstream parser
// copies linked defaults, selects the first choice and adds a missing $0
// when the template contains numbered placeholders.
export function expandSnippet(template) {
  const snippet = new SnippetParser().parse(template.replace(/\r\n|\r/g, '\n'), true);
  const text = snippet.toString();
  const tabstops = [];
  let offset = 0, valid = true, final = false;
  snippet.walk(marker => {
    // Nested placeholders and transforms need edit tracking beyond simple
    // linked ranges. Keep their default rendering without an editing session.
    if (marker.transform) {
      valid = false;
      return false;
    }
    if (marker instanceof Placeholder) {
      const { index } = marker;
      if (tabstops.length >= 512 || !Number.isSafeInteger(index) || index > 0xffff_ffff ||
          (index === 0 && final) || snippet.enclosingPlaceholders(marker).length) {
        valid = false;
        return false;
      }
      if (index === 0) final = true;
      tabstops.push({ index, start: offset, end: offset + snippet.fullLen(marker) });
    }
    offset += marker.len();
    return true;
  });
  return valid && final ? { text, tabstops } : { text };
}

// Convert the insertion point only once, after earlier edits (e.g. imports)
// have been included. JavaScript string offsets already count UTF-16 units.
export function absoluteTabstops(tabstops, text, insertion = text.length) {
  if (!tabstops) return undefined;
  const base = text.slice(0, insertion).replace(/\r\n/g, '\n').length;
  return tabstops.map(({ index, start, end }) => ({ index, start: base + start, end: base + end }));
}
