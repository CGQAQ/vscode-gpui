// Draws diagrams that are written as for Mermaid. The result is a picture as
// SVG without scripts, styles or anything to load.
import { packet, pie, quadrant, radar, sankey, treemap, xychart } from './charts.mjs';
import { colors as palette } from './colors.mjs';
import { flowchart } from './flowchart.mjs';
import { sequence } from './sequence.mjs';
import { Mistake, read } from './source.mjs';
import { states } from './state.mjs';
import { quote, tag } from './svg.mjs';
import { architecture, c4 } from './systems.mjs';
import { classes, entities, requirements } from './tables.mjs';
import { Words } from './text.mjs';
import { gantt, git, journey, timeline } from './times.mjs';
import { block, kanban, mindmap } from './trees.mjs';

const KINDS = [
  [/^\s*(flowchart|flowchart-elk|graph)\b/, 'flowchart', flowchart],
  [/^\s*sequenceDiagram\b/, 'sequence', sequence],
  [/^\s*classDiagram(-v2)?\b/, 'class', classes],
  [/^\s*stateDiagram(-v2)?\b/, 'state', states],
  [/^\s*erDiagram\b/, 'er', entities],
  [/^\s*requirementDiagram\b/, 'requirement', requirements],
  [/^\s*pie\b/, 'pie', pie],
  [/^\s*gantt\b/, 'gantt', gantt],
  [/^\s*journey\b/, 'journey', journey],
  [/^\s*timeline\b/, 'timeline', timeline],
  [/^\s*gitGraph\b/, 'gitGraph', git],
  [/^\s*mindmap\b/, 'mindmap', mindmap],
  [/^\s*quadrantChart\b/, 'quadrantChart', quadrant],
  [/^\s*xychart(-beta)?\b/, 'xychart', xychart],
  [/^\s*radar(-beta)?\b/, 'radar', radar],
  [/^\s*sankey(-beta)?\b/, 'sankey', sankey],
  [/^\s*treemap(-beta)?\b/, 'treemap', treemap],
  [/^\s*packet(-beta)?\b/, 'packet', packet],
  [/^\s*kanban\b/, 'kanban', kanban],
  [/^\s*block(-beta)?\b/, 'block', block],
  [/^\s*C4(Context|Container|Component|Dynamic|Deployment)\b/, 'c4', c4],
  [/^\s*architecture(-beta)?\b/, 'architecture', architecture],
];

function drawn(kind, source, tools) {
  try {
    return kind(source, tools);
  } catch (error) {
    throw error instanceof RangeError ? new Mistake('The diagram is too large, or nested too deeply.') : error;
  }
}

/** The kind of a diagram, by its first line. */
export function kindOf(source) {
  const first = read(source).lines[0]?.text ?? '';
  return KINDS.find(([start]) => start.test(first))?.[1] ?? null;
}

/**
 * - `theme`, `themeVariables`: colors, as in the settings of Mermaid
 * - `measure`: how wide a text is, with `{ size, bold, italic }`
 * - `family`, `size`: the font
 * - `id`: a name for the picture
 * - `fits`: whether it gets smaller if the page has less room
 */
export function draw(text, { theme = 'default', themeVariables = {}, measure, family, size = 14, id, fits = false, settings: outer = {} } = {}) {
  const source = read(text);
  const first = source.lines[0];
  if (!first) throw new Mistake('The diagram is empty.');
  const kind = KINDS.find(([start]) => start.test(first.text));
  if (!kind) throw new Mistake(`"${first.text.trim().split(/\s/)[0]}" is no kind of diagram that can be drawn here.`, first.number);
  // A diagram can choose another theme, and change its colors.
  const own = source.settings, other = typeof own.theme === 'string' && own.theme !== 'vscode' && own.theme !== 'null';
  const colors = palette(other ? own.theme : theme, { ...(other ? {} : themeVariables), ...own.themeVariables });
  const settings = { ...outer, ...own };
  const words = new Words({ measure, size: length(own.themeVariables?.fontSize) ?? size, family });
  const { inside, bounds } = drawn(kind[2], source, { words, colors, settings });
  // There can be nothing in it yet.
  if (bounds.left > bounds.right) bounds.add(0, 0);
  let top = bounds.top - 8;
  const label = words.label(source.title, { size: words.size * 1.25, room: 900 });
  const left = Math.min(bounds.left - 8, (bounds.left + bounds.right - label.width) / 2 - 4);
  const width = Math.max(bounds.width + 16, label.width + 8, 16);
  const middle = (bounds.left + bounds.right) / 2;
  let title = '';
  if (label.width) {
    top -= label.height + 8;
    title = words.draw(label, middle, top + label.height / 2 + 2, colors.title);
  }
  const height = Math.max(bounds.bottom + 8 - top, 16);
  const round = value => Math.round(value * 100) / 100;
  const name = source.name || source.title;
  const svg = tag('svg', {
    id, xmlns: 'http://www.w3.org/2000/svg', width: fits ? '100%' : round(width), height: fits ? null : round(height), viewBox: `${round(left)} ${round(top)} ${round(width)} ${round(height)}`,
    role: 'img', 'aria-roledescription': kind[1], 'aria-label': name || kind[1], 'font-family': family,
    style: fits ? `max-width: ${round(width)}px;` : null,
  }, name ? tag('title', {}, quote(name)) : '', source.description ? tag('desc', {}, quote(source.description)) : '', title, inside);
  return { svg, kind: kind[1], name: name || kind[1], width, height };
}

const length = value => { const number = parseFloat(value); return number >= 6 && number <= 60 ? number : undefined; };
export { Mistake };
