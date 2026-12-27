// The colors of a diagram. They come from the theme that the editor or the
// diagram names, and from what a diagram sets itself.

const NAMES = { black: '#000000', white: '#ffffff', red: '#ff0000', green: '#008000', blue: '#0000ff', yellow: '#ffff00', orange: '#ffa500', purple: '#800080', pink: '#ffc0cb', gray: '#808080', grey: '#808080', lightgrey: '#d3d3d3', lightgray: '#d3d3d3', darkgrey: '#a9a9a9', darkgray: '#a9a9a9', lightblue: '#add8e6', lightgreen: '#90ee90', lightyellow: '#ffffe0', brown: '#a52a2a', cyan: '#00ffff', magenta: '#ff00ff', navy: '#000080', teal: '#008080', silver: '#c0c0c0', maroon: '#800000', olive: '#808000', lime: '#00ff00', gold: '#ffd700', coral: '#ff7f50', salmon: '#fa8072', tomato: '#ff6347', crimson: '#dc143c', indigo: '#4b0082', violet: '#ee82ee', beige: '#f5f5dc', khaki: '#f0e68c', skyblue: '#87ceeb', steelblue: '#4682b4', transparent: '#00000000' };

/** Red, green, blue and how much shows, from 0 to 1, or nothing for other texts. */
export function parse(color) {
  let text = String(color ?? '').trim().toLowerCase();
  text = NAMES[text] ?? text;
  const hex = /^#([\da-f]{3,4}|[\da-f]{6}|[\da-f]{8})$/.exec(text)?.[1];
  if (hex) {
    const long = hex.length < 6 ? [...hex].map(sign => sign + sign).join('') : hex;
    const [r, g, b, a = 255] = long.match(/../g).map(part => parseInt(part, 16));
    return [r / 255, g / 255, b / 255, a / 255];
  }
  const [, kind, list] = /^(rgb|hsl)a?\(([^()]*)\)$/.exec(text) ?? [];
  const [a, b, c, d = 1] = (list ?? '').split(/[\s,/]+/).filter(Boolean).map(part => part.endsWith('%') ? parseFloat(part) / 100 : parseFloat(part));
  if (![a, b, c, d].every(Number.isFinite)) return null;
  if (kind === 'rgb') return [a / 255, b / 255, c / 255, d];
  return [...fromHue(a, b, c), d];
}

function fromHue(hue, saturation, light) {
  const part = n => {
    const k = (n + (((hue % 360) + 360) % 360) / 30) % 12;
    return light - saturation * Math.min(light, 1 - light) * Math.max(-1, Math.min(k - 3, 9 - k, 1));
  };
  return [part(0), part(8), part(4)];
}

const hex = parts => `#${parts.slice(0, 3).map(part => Math.round(Math.min(1, Math.max(0, part)) * 255).toString(16).padStart(2, '0')).join('')}`;

/** A color between two others. */
export function mix(from, to, part) {
  const [a, b] = [parse(from), parse(to)];
  return a && b ? hex(a.map((value, ix) => value + (b[ix] - value) * part)) : from;
}

/** A color that is closer to the background. */
export const faint = (color, back) => mix(color, back, 0.35);

export function luminance(color) {
  const parts = parse(color);
  if (!parts) return 0.5;
  const [r, g, b] = parts.map(part => part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function contrast(a, b) {
  const [x, y] = [luminance(a), luminance(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

/** The color for a text on another color. */
export const on = (back, text) => contrast(back, text) >= 4 ? text : contrast(back, '#ffffff') > contrast(back, '#1f1f1f') ? '#ffffff' : '#1f1f1f';

const THEMES = {
  default: { background: '#ffffff', textColor: '#333333', lineColor: '#333333', primaryColor: '#ececff', primaryBorderColor: '#9370db', clusterBkg: '#ffffde', clusterBorder: '#aaaa33', noteBkgColor: '#fff5ad', noteBorderColor: '#aaaa33', edgeLabelBackground: '#e8e8e8', secondaryColor: '#ffffde', tertiaryColor: '#e9f1f6' },
  base: { background: '#f4f4f4', textColor: '#333333', lineColor: '#333333', primaryColor: '#fff4dd', primaryBorderColor: '#c9bfa8', clusterBkg: '#eceafc', clusterBorder: '#a9a4d0', noteBkgColor: '#fff5ad', noteBorderColor: '#aaaa33' },
  dark: { background: '#333333', textColor: '#cccccc', lineColor: '#d3d3d3', primaryColor: '#1f2020', primaryBorderColor: '#cccccc', clusterBkg: '#474949', clusterBorder: '#808080', noteBkgColor: '#fff5ad', noteTextColor: '#1f1f1f', noteBorderColor: '#aaaa33', edgeLabelBackground: '#585858', darkMode: true },
  forest: { background: '#ffffff', textColor: '#333333', lineColor: '#000000', primaryColor: '#cde498', primaryBorderColor: '#13540c', clusterBkg: '#cdffb2', clusterBorder: '#6eaa49', noteBkgColor: '#fff5ad', noteBorderColor: '#6eaa49', edgeLabelBackground: '#e8e8e8' },
  neutral: { background: '#ffffff', textColor: '#333333', lineColor: '#666666', primaryColor: '#eeeeee', primaryBorderColor: '#999999', clusterBkg: '#fbfbfb', clusterBorder: '#999999', noteBkgColor: '#666666', noteTextColor: '#ffffff', noteBorderColor: '#999999', edgeLabelBackground: '#ffffff' },
};

/** All colors that the drawings use. */
export function colors(theme = 'default', own = {}) {
  const set = Object.fromEntries(Object.entries(own ?? {}).filter(([key, value]) => key === 'darkMode' || typeof value === 'number' || (typeof value === 'string' && !/[<>;{}\\]|url\(/i.test(value))));
  const all = { ...(THEMES[theme] ?? THEMES.default), ...set };
  const dark = all.darkMode ?? luminance(all.background) < 0.2;
  const back = all.background;
  const text = all.textColor ?? all.primaryTextColor;
  const fill = all.mainBkg ?? all.primaryColor;
  const stroke = all.nodeBorder ?? all.primaryBorderColor ?? mix(fill, text, 0.5);
  const scale = Array.from({ length: 12 }, (_, ix) => all[`cScale${ix}`] ?? all[`pie${ix + 1}`]);
  const known = scale.filter(Boolean);
  scale.forEach((color, ix) => {
    if (color) return;
    // Without names, colors all around the circle, as strong as the theme is.
    scale[ix] = known.length ? mix(known[ix % known.length], dark ? '#000000' : '#ffffff', 0.35)
      : hex(fromHue((240 + ix * 67) % 360, 0.55, dark ? 0.4 : 0.76));
  });
  return {
    dark, back, text, fill, stroke, scale,
    line: all.lineColor ?? text,
    onFill: set.nodeTextColor ?? all.primaryTextColor ?? on(fill, text),
    title: all.titleColor ?? text,
    groupFill: all.clusterBkg, groupStroke: all.clusterBorder,
    label: all.edgeLabelBackground ?? back,
    second: all.secondaryColor ?? mix(fill, back, 0.5),
    third: all.tertiaryColor ?? mix(fill, back, 0.7),
    note: all.noteBkgColor, onNote: all.noteTextColor ?? on(all.noteBkgColor, text), noteStroke: all.noteBorderColor,
    soft: mix(text, back, 0.35), grid: mix(text, back, 0.8),
    error: all.errorTextColor ?? '#cc3333',
    all,
  };
}

/** `fill:#f9f,stroke-width:4px` as attributes. Only what cannot load anything. */
export function styles(text) {
  const found = {};
  for (const part of String(text ?? '').split(/[;,](?![^()]*\))/)) {
    const [, name, value] = /^\s*([\w-]+)\s*:\s*(.+?)\s*$/.exec(part) ?? [];
    if (!name || /[<>{}\\"]|url|javascript/i.test(value)) continue;
    const clean = value.replace(/\s*!important$/i, '');
    if (/^(fill|stroke|color|background|background-color|border)$/.test(name) ? parse(clean) || /^none$/i.test(clean) : /^(stroke-width|stroke-dasharray|opacity|fill-opacity|stroke-opacity|font-size|font-weight|font-style|text-decoration|rx|ry)$/.test(name)) {
      found[name.replace(/^background(-color)?$/, 'fill').replace(/^border$/, 'stroke')] = clean;
    }
  }
  return found;
}
