// Reads the formulas of notebooks, which the window draws itself.
import { letter } from './symbols.mjs';
import { read, TexError } from './tex.mjs';

const MOST = 5000;

/**
 * LaTeX of an output as Markdown, in which dollars stand around formulas. One
 * large pair of brackets is a formula without them.
 */
export function asMarkdown(latex) {
  const text = latex.trim();
  if (!/^\\left(?![a-zA-Z@])/.test(text)) return latex;
  let depth = 0, closed = false;
  for (const [token] of text.matchAll(/\\(?:[a-zA-Z@]+|[^])|%[^\n]*|\S/g)) {
    if (token.startsWith('%')) continue;
    if (closed || token === '$' || token === '\\verb') return latex;
    if (token === '\\left') depth++;
    else if (token === '\\right') depth--;
    else if (!depth) closed = true;
  }
  if (!closed) return latex;
  try {
    read(text, {});
  } catch {
    return latex;
  }
  return `$${text.replace(/\n\s*\n/g, '\n')}$`;
}

/** The tree with only what matters for a drawing. Room is a part of its own. */
function plain(node) {
  const { gap, ...own } = node;
  for (const [key, value] of Object.entries(own)) {
    if (value?.k) own[key] = plain(value);
  }
  if (own.k === 'row') {
    own.items = own.items.flatMap(item => item.gap ? [{ k: 'space', width: item.gap }, plain(item)] : [plain(item)]);
  } else if (own.k === 'table') {
    own.rows = own.rows.map(({ cells, tag, ...row }) => ({ ...row, cells: cells.map(plain), ...tag && { tag: plain(tag) } }));
  } else if (own.k === 'sign') {
    const { text, kind, large, size, grows } = own;
    return { k: 'sign', text: kind === 'var' ? letter(text, 'it') : text, ...large && { large }, ...size && { size }, ...grows && { grows } };
  }
  return own;
}

/**
 * The trees of some formulas as JSON, or why there is none. What one of them
 * defines stays in `globals` for the others.
 */
export function readFormulas(formulas, { macros, globals }) {
  let last = 0;
  const number = () => ++last;
  return formulas.slice(0, MOST).map(([text, display]) => {
    try {
      return [JSON.stringify(plain(read(text, { display, macros, globals, number }))), ''];
    } catch (error) {
      if (!(error instanceof TexError)) throw error;
      return [null, 'ParseError: ' + error.message];
    }
  });
}
