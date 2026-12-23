// The color of a suggestion, which can be its name, its detail or at either
// end of its documentation. The native list shows it as a small square.
import { Color, HSLA, RGBA } from 'vs/base/common/color.js';

const part = String.raw`\s*(\d{1,3}(?:\.\d+)?)%?(?:deg)?\s*`;
const source = '#([\\da-f]{8}|[\\da-f]{6}|[\\da-f]{3,4})(?![\\da-f])|' +
  `(rgb|hsl)a?\\(${part}[, ]${part}[, ]${part}(?:[,/]\\s*[\\d.]+%?\\s*)?\\)`;
const whole = new RegExp(`^(?:${source})$`, 'i'), anywhere = new RegExp(source, 'i');

function parse([, hex, space, ...parts]) {
  if (hex) return parseInt(hex.length < 6 ? [...hex.slice(0, 3)].map(digit => digit + digit).join('') : hex.slice(0, 6), 16);
  const [a, b, c] = parts.map(Number);
  const { r, g, b: blue } = space.toLowerCase() === 'rgb' ? new RGBA(a, b, c)
    : new Color(new HSLA(a % 360, Math.min(b / 100, 1), Math.min(c / 100, 1), 1)).rgba;
  return r << 16 | g << 8 | blue;
}

export function suggestionColor(label, { detail, documentation }) {
  const exact = whole.exec(label) ?? whole.exec(detail ?? '');
  if (exact) return parse(exact);
  const text = (typeof documentation === 'string' ? documentation : documentation?.value)?.slice(0, 4096) ?? '';
  const found = anywhere.exec(text);
  if (found && (found.index === 0 || found.index + found[0].length === text.length)) return parse(found);
}
