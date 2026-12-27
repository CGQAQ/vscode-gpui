// Finds formulas in Markdown: `$…$`, `$$…$$` and blocks of code in the language `math`.
import { render } from './mathml.mjs';

const word = text => text !== undefined && /[\w\d]/.test(text);

/** Whether a dollar can start or end a formula. So `$5 and $10` has none. */
const opens = (text, at) => text[at - 1] !== '$' && text[at - 1] !== '\\' && !word(text[at - 1]);
const closes = (text, at) => text[at + 1] !== '$' && !word(text[at + 1]);

const isEscaped = (text, at) => {
  let first = at;
  while (text[first - 1] === '\\') first--;
  return (at - first) % 2 === 1;
};

/** The place of the next dollars that no backslash belongs to. */
function next(text, mark, from) {
  let at = text.indexOf(mark, from);
  while (at >= 0 && isEscaped(text, at)) at = text.indexOf(mark, at + 1);
  return at;
}

function inline(state, silent) {
  const { src: text, pos: start, posMax } = state;
  if (text[start] !== '$') return false;
  const double = text[start + 1] === '$', mark = double ? '$$' : '$', first = start + mark.length;
  const skip = () => {
    if (!silent) state.pending += mark;
    state.pos += mark.length;
    return true;
  };
  if (!double && !opens(text, start)) return skip();
  const end = next(text, mark, first);
  if (end < 0 || end + mark.length > posMax || end === first || (!double && !closes(text, end))) return skip();
  // As on GitHub, `$`…`$` leaves everything between as it is.
  const [, code] = /^`([^]*)`$/.exec(text.slice(first, end)) ?? [];
  const content = code ?? text.slice(first, end);
  if (!content.trim()) return skip();
  if (!silent) Object.assign(state.push(double ? 'math_inline_block' : 'math_inline', 'math', 0), { markup: mark, content });
  state.pos = end + mark.length;
  return true;
}

function block(state, start, end, silent) {
  const { src: text, bMarks, eMarks, tShift, sCount, blkIndent } = state;
  const line = at => text.slice(bMarks[at] + tShift[at], eMarks[at]);
  if (sCount[start] - blkIndent >= 4 || !line(start).startsWith('$$')) return false;
  let first = line(start).slice(2).trim(), last = '', at = start, found = false;
  if (first.endsWith('$$')) {
    first = first.slice(0, -2);
    found = true;
  }
  // The rest of the line is text, so that the formula stands in a paragraph.
  if (first.includes('$$') || (found && !first.trim())) return false;
  if (silent) return true;
  while (!found && ++at < end) {
    if (line(at) && sCount[at] < blkIndent) break;
    if (line(at).trimEnd().endsWith('$$')) {
      last = line(at).trimEnd().slice(0, -2);
      found = true;
    }
  }
  state.line = Math.min(at + 1, end);
  const middle = at > start ? state.getLines(start + 1, Math.min(at, end), tShift[start], true) : '';
  Object.assign(state.push('math_block', 'math', 0), { block: true, content: [first, middle + last].join('\n').trim(), map: [start, state.line], markup: '$$' });
  return true;
}

/** Adds formulas to markdown-it. `macros` gives names with their texts. */
export function formulas(md, { macros = () => undefined } = {}) {
  md.inline.ruler.after('escape', 'math_inline', inline);
  md.block.ruler.after('blockquote', 'math_block', block, { alt: ['paragraph', 'reference', 'blockquote', 'list'] });
  // All of a document at once: names that one formula defines count for the
  // next ones, and equations have numbers.
  md.core.ruler.push('math', state => {
    const globals = new Map(), own = macros();
    let last = 0;
    const number = () => ++last;
    const draw = (token, display) => { token.meta = { ...token.meta, math: render(token.content, { display, macros: own, globals, number }) }; };
    for (const token of state.tokens) {
      if (token.type === 'fence' && token.info.trim().toLowerCase() === 'math') Object.assign(token, { type: 'math_block', content: token.content.trim() });
      if (token.type === 'math_block') draw(token, true);
      for (const child of token.children ?? []) if (child.type.startsWith('math_inline')) draw(child, child.type === 'math_inline_block');
    }
  });
  const show = (tokens, at) => tokens[at].meta.math;
  md.renderer.rules.math_inline = md.renderer.rules.math_inline_block = show;
  md.renderer.rules.math_block = (tokens, at, options, env, self) => `<p${self.renderAttrs(tokens[at])}>${show(tokens, at)}</p>\n`;
  return md;
}
