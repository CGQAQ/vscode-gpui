// Writes a formula as MathML, which web pages can show by themselves.
import { read, TexError } from './tex.mjs';

const escape = text => String(text).replace(/[&<>"]/g, sign => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[sign]);
const em = width => `${Number(width.toFixed(4))}em`;
const element = (name, inner, about = {}) =>
  `<${name}${Object.entries(about).map(([key, value]) => value === undefined ? '' : ` ${key}="${escape(value)}"`).join('')}>${inner}</${name}>`;
const styled = rules => Object.entries(rules).filter(([, value]) => value !== undefined && value !== '').map(row => row.join(':')).join(';') || undefined;

/** An operator without any room or size of its own. The gaps are in the tree. */
const operator = (text, about) => element('mo', escape(text), { lspace: '0', rspace: '0', stretchy: 'false', movablelimits: 'false', ...about });
const fence = (text, form) => text ? operator(text, { form, fence: 'true', stretchy: 'true', symmetric: 'true' }) : '';

function sign({ text, kind, large, name, size, grows, prime }, style) {
  // They are high up already.
  if (prime) return element('mpadded', operator(text), { voffset: '-0.35em' });
  if (kind === 'num') return element('mn', escape(text));
  if (kind === 'var') return element('mi', escape(text));
  if (kind === 'text') return element('mtext', escape(text));
  if (name) return element('mi', escape(text.replaceAll(' ', '\u2009')), { mathvariant: 'normal' });
  if (size) return operator(text, { stretchy: 'true', symmetric: 'true', minsize: em(size), maxsize: em(size) });
  if (grows) return operator(text, { stretchy: 'true', symmetric: 'true' });
  if (large) return operator(text, { largeop: style === 0 ? 'true' : 'false' });
  if (kind === 'ord' && /^[\p{L}\p{N}∞∅]$/u.test(text)) return element('mi', escape(text), { mathvariant: 'normal' });
  return operator(text);
}

const LOOKS = { bf: 'font-weight:bold', it: 'font-style:italic', sf: 'font-family:sans-serif', tt: 'font-family:monospace' };

function rows(node, style) {
  const { rows, align, kind, bars = [], lines = [] } = node, tagged = rows.some(({ tag }) => tag);
  const width = Math.max(...rows.map(({ cells }) => cells.length));
  const line = found => found && (found.dashed ? 'dashed' : 'solid');
  const all = rows.map(({ cells, gap, tag }, i) => {
    const [above, below] = [i, i + 1].map(at => line(lines.find(line => line.at === at)));
    const inner = Array.from({ length: width }, (_, j) => {
      const side = align[kind === 'aligned' ? j % align.length : Math.min(j, align.length - 1)] ?? 'c';
      const about = { style: styled({
        'text-align': { l: 'left', r: 'right;text-align:-webkit-right' }[side], 'padding-bottom': gap && `calc(var(--tex-row) + ${em(gap)})`,
        // The second of two columns goes on where the first ends.
        'padding-left': kind === 'aligned' ? j && j % 2 === 0 ? '2em' : '0' : undefined,
        'border-top': i === 0 && above ? `1px ${above}` : undefined, 'border-bottom': below && `1px ${below}`,
        'border-left': j === 0 && bars.some(({ at }) => at === 0) ? `1px ${line(bars.find(({ at }) => at === 0))}` : undefined,
        'border-right': line(bars.find(({ at }) => at === j + 1)) && `1px ${line(bars.find(({ at }) => at === j + 1))}`,
      }) };
      return element('mtd', cells[j] ? write(cells[j], style) : '', about);
    });
    if (tagged) inner.push(element('mtd', tag ? write(tag, 1) : '', { class: 'tex-tag' }));
    return element('mtr', inner.join(''));
  });
  return element('mtable', all.join(''), { class: `tex-${kind}`, displaystyle: String(style === 0), scriptlevel: style === 2 ? '1' : undefined });
}

/** One part in this style, without the gap before it. */
function part(node, style) {
  const inner = (child, own = style) => child ? write(child, own) : '<mrow></mrow>';
  const small = style < 2 ? 2 : 3;
  switch (node.k) {
    case 'row': return element('mrow', node.items.map(item => write(item, style)).join(''));
    case 'sign': return sign(node, style);
    case 'text': return element('mtext', escape(node.text).replace(/^ | $/g, '\u00A0'), { style: LOOKS[node.font] });
    case 'space': return element('mspace', '', { width: em(node.width) });
    case 'rule': return element('mspace', '', { width: em(node.width), height: em(node.height), style: 'background:currentColor' });
    case 'frac': {
      const own = node.style ?? style, below = own === 0 ? 1 : Math.min(3, Math.max(2, own + 1));
      const line = node.bar === undefined ? undefined : em(node.bar);
      const drawn = element('mfrac', inner(node.top, below) + inner(node.bottom, below), { linethickness: line, displaystyle: own !== style ? String(own === 0) : undefined });
      return node.left || node.right ? element('mrow', fence(node.left, 'prefix') + drawn + fence(node.right, 'postfix')) : drawn;
    }
    case 'root': return node.degree ? element('mroot', inner(node.body) + inner(node.degree, 3)) : element('msqrt', inner(node.body));
    case 'script': {
      const { base, sub, sup, stacked } = node, both = sub && sup;
      const name = stacked ? both ? 'munderover' : sub ? 'munder' : 'mover' : both ? 'msubsup' : sub ? 'msub' : 'msup';
      return element(name, inner(base) + (sub ? inner(sub, small) : '') + (sup ? inner(sup, small) : ''));
    }
    case 'accent': {
      const { mark, grows, below } = node, base = inner(node.base);
      if (mark === '_' || (mark === '¯' && grows)) return element('mrow', base, { class: below ? 'tex-under' : 'tex-over' });
      if (mark === '^' && grows) return element('mrow', base, { class: 'tex-hat' });
      return element(below ? 'munder' : 'mover', base + operator(mark, { stretchy: String(grows) }), below ? { accentunder: 'true' } : { accent: 'true' });
    }
    case 'arrow': {
      const pad = child => element('mrow', `<mspace width="0.4em"></mspace>${inner(child, small)}<mspace width="0.4em"></mspace>`);
      return element(node.below ? 'munderover' : 'mover', operator(node.mark, { stretchy: 'true' }) + (node.below ? pad(node.below) : '') + pad(node.above));
    }
    case 'fence': return element('mrow', fence(node.left, 'prefix') + inner(node.body) + fence(node.right, 'postfix'));
    case 'class': return inner(node.body);
    case 'style': {
      const own = node.style ?? style, about = { style: node.scale === undefined ? undefined : `font-size:${em(node.scale)}` };
      if (own !== style) Object.assign(about, { displaystyle: String(own === 0), scriptlevel: String(Math.max(0, own - 1)) });
      return element('mstyle', inner(node.body, own), about);
    }
    case 'color': return element('mrow', inner(node.body), { class: node.back ? 'tex-back' : undefined,
      style: styled({ color: node.color, background: node.back, border: node.border && `1px solid ${node.border}` }) });
    case 'box': return element('mrow', inner(node.body), { class: `tex-${node.kind}` });
    case 'raise': return element('mrow', inner(node.body), { style: `position:relative;top:${em(-node.height)}` });
    case 'phantom': {
      const about = { ...node.flat && { height: '0', depth: '0' }, ...node.narrow && { width: '0', lspace: { l: '-1width', c: '-0.5width' }[node.side] } };
      const body = node.shown ? inner(node.body) : element('mphantom', inner(node.body));
      return Object.keys(about).length ? element('mpadded', body, about) : body;
    }
    case 'table': return rows(node, node.style);
    case 'tagged': return inner(node.body);
  }
  throw new Error('Unknown part of a formula: ' + node.k);
}

function write(node, style) {
  const text = part(node, style);
  if (!node.gap) return text;
  return node.k === 'sign' && text.startsWith('<mo lspace="0"') ? text.replace('lspace="0"', `lspace="${em(node.gap)}"`) : `<mrow><mspace width="${em(node.gap)}"></mspace>${text}</mrow>`;
}

/** The page's text for a formula. A mistake shows the source and says what is wrong. */
export function render(text, options = {}) {
  const { display = false } = options;
  try {
    const tree = read(text, options), math = element('math',
      `<semantics>${element('mrow', write(tree, display ? 0 : 1))}${element('annotation', escape(text), { encoding: 'application/x-tex' })}</semantics>`,
      { xmlns: 'http://www.w3.org/1998/Math/MathML', display: display ? 'block' : 'inline' });
    if (!display) return `<span class="tex">${math}</span>`;
    const tag = tree.k === 'tagged' ? `<span class="tex-tag"><math>${write(tree.tag, 1)}</math></span>` : '';
    return `<span class="tex-display">${math}${tag}</span>`;
  } catch (error) {
    if (!(error instanceof TexError)) throw error;
    return `<span class="tex-error" title="${escape('ParseError: ' + error.message)}">${escape(text)}</span>`;
  }
}
