// What the CSS of decorations means, for a renderer that has none. The options
// become declarations as in VS Code. Everything after a semicolon in a value
// lands in its style sheet too, and many extensions count on that.
import { Color } from 'vs/base/common/color.js';
import { URI } from 'vs/base/common/uri.js';

const BORDER = ['border', 'borderColor', 'borderRadius', 'borderStyle', 'borderWidth'];
const RANGE = [
  'backgroundColor', 'outline', 'outlineColor', 'outlineStyle', 'outlineWidth', ...BORDER,
  'fontStyle', 'fontWeight', 'textDecoration', 'cursor', 'color', 'opacity', 'letterSpacing',
];
const CONTENT = [
  ...BORDER, 'verticalAlign', 'fontStyle', 'fontWeight', 'fontSize', 'fontFamily', 'textDecoration', 'color',
  'opacity', 'backgroundColor', 'margin', 'padding', 'width', 'height',
];
/** Larger pictures are for something else. */
const MOST_BYTES = 1 << 20;

/** A color as an extension wrote it, or its name in the theme. */
export function color(value) {
  const name = /^theme\(([\w.-]{1,128})\)$/.exec(value)?.[1];
  if (name) return name;
  if (typeof value !== 'string' || value.length > 128) return;
  const css = value.trim().toLowerCase().replace(/,\s*\./g, ',0.');
  if (css.startsWith('#') && !/^#[a-f\d]+$/.test(css)) return;
  try {
    const parsed = Color.Format.CSS.parse(css);
    if (parsed) return Color.Format.CSS.formatHexA(parsed);
  } catch { /* Unsupported CSS is ignored. */ }
}

const plain = value => typeof value?.id === 'string' ? `theme(${value.id})` : value;

/** The path of a picture, or its content. Nothing is loaded from the network. */
export function picture(value) {
  if (!value) return;
  const uri = typeof value === 'string' ? URI.parse(value) : URI.revive(value);
  if (uri.scheme === 'file') return uri.fsPath;
  if (uri.scheme !== 'data') return;
  const text = uri.path + (uri.query && `?${uri.query}`) + (uri.fragment && `#${uri.fragment}`);
  const [, type, coded, body] = /^([^,;]*)(?:;(?!base64)[^,;]*)*(;base64)?,([\s\S]*)$/i.exec(text) ?? [];
  if (!body || body.length > MOST_BYTES) return;
  return `data:${type.toLowerCase()};base64,${coded ? body.replace(/\s+/g, '') : Buffer.from(body).toString('base64')}`;
}

const PARENS = String.raw`\([^()]*(?:\([^()]*\)[^()]*)*\)`;
const PART = new RegExp(String.raw`(?:[^;"'(]|"[^"]*"|'[^']*'|${PARENS})+`, 'g');
const TOKEN = new RegExp(String.raw`(?:[^\s"'(]|"[^"]*"|'[^']*'|${PARENS})+`, 'g');
const tokens = value => value.match(TOKEN) ?? [];

function* declarations(css) {
  for (const part of css.match(PART) ?? []) {
    const at = part.indexOf(':');
    if (at < 0) continue;
    yield [part.slice(0, at).trim().toLowerCase(), part.slice(at + 1).replace(/!\s*important\s*$/i, '').trim()];
  }
}

const PIXELS = { px: 1, pt: 4 / 3, rem: 16, em: 0, ch: 0, '%': 0 };
/** A length in pixels, or in what the renderer knows: `em`, `ch` and `%`. */
function length(value) {
  const [, number, unit = 'px'] = /^([+-]?(?:\d+\.?\d*|\.\d+))(px|pt|rem|em|ch|%)?$/i.exec(value) ?? [];
  if (number === undefined) return { thin: 1, medium: 3, thick: 5 }[value];
  const scale = PIXELS[unit.toLowerCase()];
  return scale ? Number(number) * scale : number.replace(/^\+/, '') + unit.toLowerCase();
}

const LINES = /^(?:none|hidden|solid|dotted|dashed|double|groove|ridge|inset|outset)$/i;
/** One value for each side, from one to four of them. */
const sides = ([top, right = top, bottom = top, left = right]) => [top, right, bottom, left];
const EDGES = ['top', 'right', 'bottom', 'left'];

function frame(value) {
  const found = { width: 3, style: 'none', color: undefined };
  for (const token of tokens(value)) {
    if (LINES.test(token)) found.style = token.toLowerCase();
    else if (length(token) !== undefined) found.width = length(token);
    else found.color = color(token);
  }
  return found;
}

function decorate(line, value) {
  for (const token of tokens(value)) {
    if (/^(?:underline|overline|line-through)$/.test(token)) line.lines.add(token);
    else if (/^(?:solid|double|dotted|dashed|wavy)$/.test(token)) line.wavy = token === 'wavy';
    else if (token === 'none') line.lines.clear();
    else if (length(token) !== undefined) line.thickness = length(token);
    else line.color = color(token) ?? line.color;
  }
}

const WEIGHTS = { normal: 400, bold: 700, bolder: 700, lighter: 300 };

function apply(style, name, value) {
  const [, side] = /^(?:margin|padding|border)-(top|right|bottom|left)$/.exec(name) ?? [];
  if (side) {
    const [kind, edge] = [name.split('-')[0], EDGES.indexOf(side)];
    if (kind === 'border') Object.entries(frame(value)).forEach(([key, value]) => style.border[key][edge] = value);
    else style[kind] = (style[kind] ?? [0, 0, 0, 0]).with(edge, length(value) ?? 0);
    return;
  }
  switch (name) {
    case 'background':
    case 'background-color': style.background = tokens(value).map(color).find(Boolean); break;
    case 'color': style.color = color(value); break;
    case 'opacity': {
      const part = parseFloat(value) / (value.endsWith('%') ? 100 : 1);
      if (part >= 0) style.opacity = Math.min(1, part);
      break;
    }
    case 'border':
      for (const [key, one] of Object.entries(frame(value))) style.border[key] = [one, one, one, one];
      break;
    case 'border-width': style.border.width = sides(tokens(value).map(token => length(token) ?? 0)); break;
    case 'border-style': style.border.style = sides(tokens(value.toLowerCase())); break;
    case 'border-color': style.border.color = sides(tokens(value).map(color)); break;
    case 'border-radius': style.radius = sides(tokens(value.split('/')[0]).map(token => length(token) ?? 0)); break;
    case 'outline': Object.assign(style.outline, frame(value)); break;
    case 'outline-width': style.outline.width = length(value) ?? 0; break;
    case 'outline-style': style.outline.style = value.toLowerCase(); break;
    case 'outline-color': style.outline.color = color(value); break;
    case 'outline-offset': style.outline.offset = length(value); break;
    case 'font-style': style.slant = /^(?:italic|oblique)/i.test(value) ? 'italic' : 'normal'; break;
    case 'font-weight': style.weight = WEIGHTS[value.toLowerCase()] ?? (Number(value) || undefined); break;
    case 'font-size': style.size = length(value); break;
    case 'font-family': style.family = value.slice(0, 256); break;
    case 'text-decoration':
      style.line = { lines: new Set() };
    // fallthrough
    case 'text-decoration-line':
    case 'text-decoration-color':
    case 'text-decoration-style':
    case 'text-decoration-thickness': decorate(style.line, value.toLowerCase()); break;
    case 'letter-spacing': style.spacing = length(value); break;
    case 'cursor': style.cursor = tokens(value.toLowerCase()).at(-1); break;
    case 'margin':
    case 'padding': style[name] = sides(tokens(value).map(token => length(token) ?? 0)); break;
    case 'width':
    case 'height': style[name] = length(value); break;
    case 'vertical-align': style.align = length(value) ?? value.toLowerCase(); break;
    case 'top':
    case 'left': style[name] = length(value); break;
    case 'position': style.position = value.toLowerCase(); break;
    case 'display': style.hidden = value.toLowerCase() === 'none'; break;
  }
}

function read(css) {
  const style = { border: { width: [3, 3, 3, 3], style: [], color: [] }, outline: { width: 3 }, line: { lines: new Set() } };
  for (const [name, value] of declarations(css)) apply(style, name, value);
  const { border, outline, line, radius, position, top, left, ...rest } = style;
  const drawn = value => value && value !== 'none' && value !== 'hidden';
  const dashed = value => value === 'dashed' || value === 'dotted';
  const width = border.width.map((width, edge) => drawn(border.style[edge]) ? width : 0);
  const edge = width.findIndex(Boolean);
  return prune({
    ...rest,
    radius: radius?.some(Boolean) ? radius : undefined,
    border: edge < 0 ? undefined : { width, color: border.color[edge], dashed: dashed(border.style[edge]) },
    outline: drawn(outline.style) && outline.width
      ? { width: outline.width, color: outline.color, offset: outline.offset, dashed: dashed(outline.style) } : undefined,
    line: line.lines.size ? {
      under: line.lines.has('underline'), over: line.lines.has('overline'), through: line.lines.has('line-through'),
      wavy: line.wavy, color: line.color, thickness: line.thickness,
    } : undefined,
    floats: position === 'absolute' || position === 'fixed',
    shift: position === 'relative' && (top || left) ? [left ?? 0, top ?? 0] : undefined,
  });
}

/** Leave out what says nothing. */
function prune(value) {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return value;
  return Object.fromEntries(Object.entries(value)
    .filter(([, item]) => item !== undefined && item !== false).map(([key, item]) => [key, prune(item)]));
}

const kebab = name => name.replace(/[A-Z]/g, letter => '-' + letter.toLowerCase());
const write = (options, names) => names.map(name => [name, plain(options?.[name])])
  .filter(([, value]) => typeof value === 'string' && value.length <= 1024)
  .map(([name, value]) => `${kebab(name)}:${value};`).join('');

/** How a range looks, from the general options and those for a kind of theme.
 *  The other kind only gives its color for the ruler where this one has none. */
export function rangeStyle(options, variant, other) {
  const gutter = picture(variant?.gutterIconPath ?? options.gutterIconPath);
  const overview = [variant, options, other].map(from => plain(from?.overviewRulerColor)).find(Boolean);
  return prune({
    ...read(write(options, RANGE) + write(variant, RANGE)),
    overview: overview && color(overview),
    gutter: gutter && { picture: gutter, size: iconSize(variant?.gutterIconSize ?? options.gutterIconSize) },
  });
}

function iconSize(value) {
  const size = tokens(String(value ?? '').toLowerCase())
    .map(token => /^(?:auto|contain|cover)$/.test(token) ? token : length(token));
  return size.length && size.every(part => part !== undefined) ? size.slice(0, 2) : undefined;
}

const firstLine = text => /^.*$/m.exec(text)[0].replace(/[ \t]+/g, ' ')
  .replace(/[\x00-\x1f\x7f]+/g, '').slice(0, 512).toWellFormed();

/** How a text or a picture beside a range looks. Later options win. */
export function contentStyle(list) {
  const from = list.findLast(options => options?.contentText !== undefined || options?.contentIconPath);
  // An empty text still has its width, its height and its colors.
  const text = typeof from?.contentText === 'string' ? firstLine(from.contentText) : undefined;
  const icon = text === undefined ? picture(from?.contentIconPath) : undefined;
  if (text === undefined && !icon) return;
  const { hidden, ...style } = read(list.map(options => write(options, CONTENT)).join(''));
  if (!hidden) return prune({ ...style, text, icon });
}
