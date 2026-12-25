// The graph of Source Control: histories, and the lines and names that VS Code
// draws for them.
import { colorRegistry, historyItemBaseRefColor, historyItemRefColor, historyItemRemoteRefColor, renderSCMHistoryItemGraph, toISCMHistoryItemViewModelArray } from 'vs/workbench/contrib/scm/browser/scmHistory.js';
import { dice, some } from './dice.mjs';

const colors = new Map([[historyItemRefColor, 'head'], [historyItemRemoteRefColor, 'remote'], [historyItemBaseRefColor, 'base'], ...colorRegistry.map((id, index) => [id, String(index)])]);
const color = id => id && colors.get(id);
document.createElementNS = (_, name) => {
  const attributes = {}, children = [];
  return { name, attributes, children, style: {}, classList: { add() {} }, setAttribute: (key, value) => { attributes[key] = value; }, append: child => children.push(child) };
};

/** `main` is checked out, `origin` is its remote branch, `base` where it comes from. */
function run(given) {
  const { commits, common, chosen = [], hide = [] } = given;
  const items = commits.map(([line, ...names]) => {
    const [id, ...parentIds] = line.split(' ');
    return { id, parentIds, subject: id, message: '', references: names.map(name => ({ id: name, name, revision: id })) };
  });
  const find = name => items.flatMap(item => item.references).find(ref => ref.id === name);
  const own = [['main', historyItemRefColor], ['origin', historyItemRemoteRefColor], ['base', historyItemBaseRefColor]].map(([name, color]) => {
    const ref = find(name);
    return ref && { ...ref, color };
  });
  // As _getGraphColorMap in the view.
  const map = new Map();
  if (own[0]) for (const ref of own) if (ref) map.set(ref.id, ref.color);
  for (const name of chosen) if (!map.has(name)) map.set(name, undefined);
  const models = toISCMHistoryItemViewModelArray(items, map, ...own, !hide.includes('incoming'), !hide.includes('outgoing'), common);
  const lanes = lanes => lanes.map(lane => `${lane.id} ${color(lane.color)}`).join(', ');
  // Commit, kind, lines above and below, names, circle, width, lines as they are drawn.
  const rows = models.map(model => {
    const { attributes, children, style } = renderSCMHistoryItemGraph(model);
    const circle = children.find(child => child.name === 'circle'), used = style => color(/--vscode-([\w-]+)/.exec(style)[1].replace('-', '.'));
    const names = (model.historyItem.references ?? []).map(ref => ref.color ? `${ref.id} ${color(ref.color)}` : ref.id);
    const paths = children.filter(child => child.name === 'path').map(({ attributes, style }) => `${used(style.stroke)} ${attributes.d.trim()}`);
    return [model.historyItem.id.replace(/^scm-graph-|-changes$/g, ''), model.kind.replace('-changes', ''), lanes(model.inputSwimlanes), lanes(model.outputSwimlanes), names.join(', '),
      `${circle.attributes.cx} ${used(circle.style.fill)}`, parseFloat(style.width), paths.join(', ')].join('|').replaceAll('scm-graph-incoming-changes', 'incoming');
  });
  return { ...given, rows };
}

// From scmHistory.test.ts.
const cases = [
  { commits: [] },
  { commits: [['a']] },
  { commits: [['a b'], ['b c'], ['c d'], ['d e'], ['e']] },
  { commits: [['a b'], ['b c d'], ['d c'], ['c e'], ['e f']] },
  { commits: [['a b c'], ['c d'], ['d e'], ['e b'], ['b f'], ['f g']] },
  { commits: [['a b c'], ['c d e'], ['e f'], ['f g'], ['d g'], ['g h'], ['b h']] },
  { commits: [['a b'], ['c d'], ['b d'], ['d e'], ['e']] },
  { commits: [['a b', 'main'], ['b c'], ['c d', 'origin'], ['d e'], ['e f g'], ['g h', 'base']] },
  ...[['origin', 'main'], ['main', 'origin']].map(([one, two]) => ({ commits: [['a b', one], ['b e'], ['c d', two], ['d e'], ['e f'], ['f g']], common: 'e' })),
  { commits: [['a b', 'origin'], ['b c d'], ['c e', 'main'], ['d e'], ['e f'], ['f g']], common: 'c' },
];
for (const seed of some('CONFORM_LANES', '1,40')) {
  const roll = dice(seed * 7919), size = 3 + roll(9), id = index => String.fromCharCode(97 + index);
  // Some parents aren't loaded yet.
  const commits = Array.from({ length: size }, (_, index) => {
    const left = size + 1 - index, many = [0, 1, 1, 1, 1, 1, 2, 2, 2, 3][roll(10)];
    const parents = index === size - 1 && roll(2) ? [] : Array.from({ length: Math.max(many, index < size - 1 ? 1 : 0) }, () => index + 1 + roll(Math.min(left, 4)));
    return [[index, ...new Set(parents)].map(id).join(' ')];
  });
  const names = ['main', 'origin', 'base', 'topic', 'tag', 'other'].filter((_, index) => roll(4) < [3, 3, 1, 2, 1, 1][index]);
  for (const name of names) commits[roll(name === 'main' || name === 'origin' ? Math.min(size, 4) : size)].push(name);
  const place = name => commits.findIndex(([, ...names]) => names.includes(name));
  const above = start => {
    const seen = new Set([start]);
    for (const index of seen) for (const parent of commits[index]?.[0].split(' ').slice(1) ?? []) seen.add(parent.charCodeAt(0) - 97);
    return seen;
  };
  const case_ = { commits };
  if (place('main') >= 0 && place('origin') >= 0) {
    const other = above(place('origin')), common = [...above(place('main'))].filter(index => other.has(index)).sort((a, b) => a - b)[0];
    if (common !== undefined) case_.common = id(common);
  }
  const chosen = names.filter(name => !['main', 'origin', 'base'].includes(name) && roll(2));
  if (chosen.length) case_.chosen = chosen;
  const hide = ['incoming', 'outgoing'].filter(() => roll(8) === 0);
  if (hide.length) case_.hide = hide;
  cases.push(case_);
}
console.log(JSON.stringify({ cases: cases.map(run) }));
