// The headings that stay at the top of a notebook while its cells scroll.
import { CellKind } from 'vs/workbench/contrib/notebook/common/notebookCommon.ts';
import { OutlineEntry } from 'vs/workbench/contrib/notebook/browser/viewModel/OutlineEntry.ts';
import { computeContent } from 'vs/workbench/contrib/notebook/browser/viewParts/notebookEditorStickyScroll.ts';
import { dice, some } from './dice.mjs';

/** Cells as levels of headings, 7 for others, with their heights. `rows` headings show already. */
function run({ cells, scrolled, rows }) {
  const views = cells.map(([level]) => ({ level, cellKind: level < 7 ? CellKind.Markup : CellKind.Code }));
  let top = 0;
  const tops = cells.map(([, height]) => (top += height) - height);
  // The tree as in the outline.
  const roots = [], path = [];
  views.forEach((cell, index) => {
    const entry = new OutlineEntry(index, cell.level, cell, String(index), false, false);
    while (path.length && path.at(-1).level >= entry.level) path.pop();
    if (path.length) path.at(-1).addChild(entry); else roots.push(entry);
    path.push(entry);
  });
  const start = cells.findIndex(([, height], index) => tops[index] + height > scrolled), last = tops.findIndex(top => top >= scrolled + 300);
  const editor = {
    scrollTop: scrolled, visibleRanges: [{ start, end: last < 0 ? cells.length : last }], cellAt: index => views[index], getLayoutInfo: () => ({ scrollHeight: top }),
    notebookOptions: { getLayoutConfiguration: () => ({ stickyScrollMode: 'flat' }) }, getViewModel: () => undefined,
  };
  const lines = computeContent(editor, { getCellViewScrollTop: cell => tops[views.indexOf(cell)] }, roots, rows * 22);
  return { cells, scrolled, rows, shown: [...lines].filter(([, { rendered }]) => rendered).map(([entry]) => entry.index).reverse() };
}

const cells = [[1, 50], [2, 50], [7, 50], [7, 50], [7, 50], [7, 50], [1, 50], [7, 50]];
// From notebookStickyScroll.test.ts.
const cases = [[0, 0], [175, 0], [175, 2], [325, 0], [325, 1], [350, 0], [125, 1], [40, 0]].map(([scrolled, rows]) => ({ cells, scrolled, rows }));
for (const seed of some('CONFORM_STICKY', '1,40')) {
  const roll = dice(seed * 7919), cells = Array.from({ length: 3 + roll(8) }, () => [roll(2) ? 7 : 1 + roll(4), 30 + 10 * roll(12)]);
  const height = cells.reduce((sum, [, height]) => sum + height, 0);
  cases.push({ cells, scrolled: roll(height), rows: roll(4) });
}
console.log(JSON.stringify({ cases: cases.map(run) }));
process.exit();
