// The drawing of parts with lines between them, for all diagrams of that kind.
import { arrange } from './arrange.mjs';
import { Bounds, curve, head, leave, shorten, tag, path } from './svg.mjs';

/**
 * - `parts`: `{ id, group?, node }` with a node of `shapes.mjs`
 * - `lines`: `{ from, to, label?, start?, end?, color, thick?, dash?, opacity?, hidden?, length?, notes? }`
 * - `groups`: `{ id, group?, label, fill, stroke, color, dash?, direction? }`
 */
export function picture(words, colors, { parts, lines, groups = [], direction = 'TB', kind = 'basis', beside, between, padding, back }) {
  const bounds = new Bounds();
  const drawing = lay({ words, colors, kind, beside, between, padding, back: back ?? colors.back }, { parts, lines, groups, direction }, bounds);
  return { inside: drawing, bounds };
}

function lay(look, { parts, lines, groups, direction }, bounds) {
  const { words, colors } = look;
  [parts, lines, groups] = nested(look, { parts, lines, groups, direction });
  const byId = new Map(parts.map(part => [part.id, part]));
  const placed = arrange({
    direction, beside: look.beside, between: look.between, padding: look.padding ?? 10,
    nodes: parts.map(({ id, group, node }) => ({ id, group, width: node.width, height: node.height })),
    lines: lines.map(({ from, to, length, label }) => ({ from, to, length, label: label?.width ? { width: label.width + 6, height: label.height + 2 } : null })),
    groups: groups.map(({ id, group, label }) => ({ id, group, title: label.width ? { width: label.width + 8, height: label.height + 4 } : { width: 0, height: 4 } })),
  });
  const under = groups.map(group => {
    const { x, y, width, height } = placed.groups.get(group.id);
    bounds.add(x, y, width, height);
    return tag('g', {},
      tag('rect', { x, y, width, height, rx: group.round ?? 3, fill: group.fill, stroke: group.stroke, 'stroke-width': group.thick ?? 1.2, 'stroke-dasharray': group.dash }),
      group.rule && group.label.width ? tag('path', { d: path`M${x},${y + group.label.height + 8}H${x + width}`, stroke: group.stroke, 'stroke-width': 1 }) : '',
      words.draw(group.label, x + width / 2, y + 5 + group.label.height / 2, group.color));
  });
  const over = [], labels = [];
  lines.forEach((line, ix) => {
    if (line.hidden) return;
    const { points: way, label } = placed.lines[ix];
    if (way.length < 2 || way.flat().some(value => !Number.isFinite(value))) return;
    const points = [...way];
    const [from, to] = [byId.get(line.from), byId.get(line.to)];
    const edge = (part, point, next) => {
      const [x, y] = placed.nodes.get(part.id);
      return leave(point, part.node.outline.map(([dx, dy]) => [x + dx - point[0], y + dy - point[1]]), next);
    };
    if (from) points[0] = edge(from, points[0], points[1]);
    if (to) points[points.length - 1] = edge(to, points.at(-1), points.at(-2));
    const [ending, cut] = head(line.end, points.at(-1), points.at(-2), line.color, look.back, line.thick);
    const [starting, cutStart] = head(line.start, points[0], points[1], line.color, look.back, line.thick);
    const drawn = shorten(shorten(points, cut).reverse(), cutStart).reverse();
    bounds.points(points);
    over.push(tag('g', { opacity: line.opacity },
      tag('path', { d: curve(drawn, line.kind ?? look.kind), fill: 'none', stroke: line.color, 'stroke-width': line.thick ?? 1.4, 'stroke-dasharray': line.dash }),
      starting, ending));
    if (line.label?.width && label) {
      const [x, y] = label;
      bounds.around(x, y, line.label.width + 6, line.label.height + 2);
      labels.push(tag('rect', { x: x - line.label.width / 2 - 3, y: y - line.label.height / 2, width: line.label.width + 6, height: line.label.height, rx: 2, fill: line.labelFill ?? colors.label }),
        words.draw(line.label, x, y, line.labelColor ?? colors.text));
    }
    // Short texts at the ends of a line.
    for (const [note, [x, y], [nx, ny]] of [[line.near, points[0], points[1]], [line.far, points.at(-1), points.at(-2)]]) {
      if (!note?.width) continue;
      const length = Math.hypot(nx - x, ny - y) || 1, [dx, dy] = [(nx - x) / length, (ny - y) / length];
      const [px, py] = [x + dx * 20 + Math.abs(dy) * (note.width / 2 + 7), y + dy * 20 - Math.abs(dx) * (note.height / 2 + 2)];
      bounds.around(px, py, note.width, note.height);
      labels.push(words.draw(note, px, py, colors.text));
    }
  });
  const nodes = parts.map(part => {
    const [x, y] = placed.nodes.get(part.id);
    bounds.around(x, y, part.node.width, part.node.height);
    return part.node.draw(x, y);
  });
  return [...under, ...over, ...labels, ...nodes];
}

/** A group with a direction of its own is a picture in the picture, if no line leads into it. */
function nested(look, all) {
  let { parts, lines, groups } = all;
  const parent = new Map(groups.map(group => [group.id, group.group]));
  const inside = (id, group) => {
    for (let own = id; own !== undefined && own !== null; own = parent.get(own)) if (own === group) return true;
    return false;
  };
  for (const group of groups) {
    if (!group.direction || group.direction === all.direction) continue;
    const own = parts.filter(part => inside(part.group, group.id));
    const deeper = groups.filter(other => other !== group && inside(other.group, group.id));
    const ids = new Set([...own, ...deeper].map(({ id }) => id));
    if (!own.length || lines.some(line => ids.has(line.from) !== ids.has(line.to))) continue;
    const bounds = new Bounds();
    const within = lay(look, {
      parts: own.map(part => part.group === group.id ? { ...part, group: undefined } : part),
      lines: lines.filter(line => ids.has(line.from)),
      groups: deeper.map(other => other.group === group.id ? { ...other, group: undefined } : other),
      direction: group.direction,
    }, bounds);
    const top = group.label.height + 14;
    const [width, height] = [Math.max(bounds.width, group.label.width) + 28, bounds.height + top + 14];
    const node = {
      width, height, outline: [[-width / 2, -height / 2], [width / 2, -height / 2], [width / 2, height / 2], [-width / 2, height / 2]],
      draw: (x, y) => tag('g', {},
        tag('rect', { x: x - width / 2, y: y - height / 2, width, height, rx: group.round ?? 3, fill: group.fill, stroke: group.stroke, 'stroke-width': group.thick ?? 1.2, 'stroke-dasharray': group.dash }),
        look.words.draw(group.label, x, y - height / 2 + 5 + group.label.height / 2, group.color),
        tag('g', { transform: `translate(${Math.round((x - (bounds.left + bounds.right) / 2) * 100) / 100},${Math.round((y - height / 2 + top - bounds.top) * 100) / 100})` }, within)),
    };
    const gone = new Set([group.id, ...ids]);
    return nested(look, {
      ...all,
      parts: [...parts.filter(part => !gone.has(part.id)), { id: group.id, group: group.group, node }],
      lines: lines.filter(line => !ids.has(line.from)),
      groups: groups.filter(other => !gone.has(other.id)),
    });
  }
  return [parts, lines, groups];
}
