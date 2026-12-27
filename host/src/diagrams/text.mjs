// The words of a diagram: their lines, how wide they are, and their drawing.
import { tag, quote } from './svg.mjs';

/** The widths of the signs from space to tilde in thousandths of the size. */
const WIDTHS = [
  278, 284, 392, 591, 556, 889, 800, 230, 333, 333, 417, 684, 278, 400, 278, 390, 556, 556, 556, 556, 556, 556, 556, 556,
  556, 556, 278, 278, 684, 684, 684, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 898, 748, 778,
  667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 302, 379, 302, 684, 556, 333, 556, 588, 500, 589, 556, 313, 589,
  566, 242, 242, 500, 242, 861, 566, 586, 588, 589, 348, 500, 339, 566, 500, 723, 500, 500, 500, 334, 260, 334, 684,
];

/** How wide a text is without a page that could measure it. */
export function guess(text, { size, bold }) {
  let width = 0;
  for (const sign of text) {
    const code = sign.codePointAt(0);
    if (code >= 32 && code < 127) width += WIDTHS[code - 32];
    else if (/\p{M}|\u200d|\ufe0f/u.test(sign)) continue;
    else if (code > 0x1100 && /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}\u3000-\u303f\uff00-\uff60]/u.test(sign)) width += 1000;
    else width += /\p{Extended_Pictographic}/u.test(sign) ? 1300 : /\p{Lu}/u.test(sign) ? 680 : 570;
  }
  return width * size / 1000 * (bold ? 1.06 : 1);
}

const NAMES = { quot: '"', amp: '&', lt: '<', gt: '>', nbsp: '\u00a0', apos: "'", semi: ';', colon: ':', hash: '#', num: '#', copy: '©', reg: '®', hearts: '♥', infin: '∞', larr: '←', rarr: '→', uarr: '↑', darr: '↓', times: '×', deg: '°', euro: '€', middot: '·', bull: '•', hellip: '…', ndash: '–', mdash: '—', check: '✓' };

/** `#35;`, `#quot;` and `&amp;` are signs. */
export const signs = text => text.replace(/[#&](?:#?(\d{1,7})|#x([\da-f]{1,6})|([a-z]+));/gi, (all, decimal, hex, name) => {
  const code = decimal ? Number(decimal) : hex ? parseInt(hex, 16) : 0;
  if (name) return NAMES[name.toLowerCase()] ?? all;
  return code > 31 && code < 0x110000 && (code < 0xd800 || code > 0xdfff) ? String.fromCodePoint(code) : '';
});

/** The parts of a text with the same look, line by line. */
function runs(source, markdown) {
  const text = source.replace(/<br\s*\/?>|\\n|\r?\n/gi, '\n').replace(/\bfa[bsrlk]?:fa-[\w-]+\s*/g, '');
  const lines = [[]];
  let bold = 0, italic = 0;
  const add = part => {
    signs(part).split('\n').forEach((words, ix) => {
      if (ix) lines.push([]);
      if (words) lines.at(-1).push({ text: words, bold: bold > 0, italic: italic > 0 });
    });
  };
  const mark = markdown ? /<\/?([a-z]\w*)[^<>]*>|(\*\*|__)|(\*|(?<!\w)_|_(?!\w))/gi : /<\/?([a-z]\w*)[^<>]*>/gi;
  let from = 0;
  for (const found of text.matchAll(mark)) {
    const [all, name, strong, soft] = found;
    const known = name && /^(b|strong|i|em|u|s|span|div|p|font|small|big|sub|sup|code|center|a|h[1-6]|ul|li|hr|pre)$/i.test(name);
    if (name && !known) continue;
    add(text.slice(from, found.index));
    from = found.index + all.length;
    const step = all[1] === '/' ? -1 : 1;
    if (/^(b|strong|h\d)$/i.test(name ?? '')) bold = Math.max(0, bold + step);
    else if (/^(i|em)$/i.test(name ?? '')) italic = Math.max(0, italic + step);
    else if (strong) bold = bold ? 0 : 1;
    else if (soft) italic = italic ? 0 : 1;
  }
  add(text.slice(from));
  return lines;
}

/** Makes the words of one picture. */
export class Words {
  constructor({ measure = guess, size = 14, family } = {}) {
    Object.assign(this, { size, family, measure });
  }

  width(text, look = {}) {
    return text ? this.measure(text, { size: this.size, ...look }) : 0;
  }

  /**
   * A text with its size. Lines break at `room`. A text in backquotes has
   * the marks of Markdown.
   */
  label(source, { room = 200, size = this.size, bold = false, italic = false, high = 1.45 } = {}) {
    let text = String(source ?? '').trim();
    const markdown = /^`[^]*`$/.test(text);
    if (markdown) text = text.slice(1, -1).trim();
    const lines = [];
    for (const line of runs(text, markdown)) {
      let own = [], width = 0;
      const close = () => {
        const last = own.at(-1);
        if (last) last.text = last.text.trimEnd();
        lines.push(own);
        [own, width] = [[], 0];
      };
      for (const run of line) {
        const look = { size, bold: bold || run.bold, italic: italic || run.italic };
        // Words of Chinese and Japanese can break everywhere.
        for (const word of run.text.match(/[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}]\s*|(?:(?![\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}])\S)+\s*|\s+/gu) ?? []) {
          const long = this.width(word, look);
          if (own.length && width + this.width(word.trimEnd(), look) > room) close();
          if (!own.length && !word.trim()) continue;
          const last = own.at(-1);
          if (last && last.look.bold === look.bold && last.look.italic === look.italic) last.text += word;
          else own.push({ text: word, look });
          width += long;
        }
      }
      close();
    }
    const widths = lines.map(line => line.reduce((sum, { text, look }) => sum + this.width(text, look), 0));
    const empty = !lines.some(line => line.length);
    const step = size * high;
    return { lines: empty ? [] : lines, size, step, widths, width: empty ? 0 : Math.max(...widths), height: empty ? 0 : lines.length * step };
  }

  /** Draw a label around a point. `side` is `start`, `middle` or `end`. */
  draw(label, x, y, color, side = 'middle', more = {}) {
    if (!label.lines.length) return '';
    const top = y - label.height / 2 + label.step / 2 + label.size * 0.35;
    const lines = label.lines.map((line, ix) => {
      const parts = line.map(({ text, look }) => look.bold || look.italic
        ? tag('tspan', { 'font-weight': look.bold ? 600 : null, 'font-style': look.italic ? 'italic' : null }, quote(text)) : quote(text));
      return tag('tspan', { x, y: top + ix * label.step }, parts);
    });
    return tag('text', { x, y: top, fill: color, 'font-size': label.size, 'text-anchor': side === 'start' ? null : side, 'xml:space': 'preserve', ...more }, lines);
  }
}
