// Commands for the cells of a notebook: those from VS Code's own tests, and
// some after each other as they come.
import { dice, some } from './dice.mjs';
import { tell } from './notebook.mjs';

const texts = [['markdown', '# One'], ['python', 'a = 1\nb = 2\n\nc = 3'], ['markdown', '## Two\ntext'], ['rust', 'let d = 4;'], ['markdown', 'only text'], ['python', ''], ['markdown', '### Three'], ['python', 'e = 5']];
const both = ['copyUp', 'copyDown', 'moveUp', 'moveDown', 'joinAbove', 'joinBelow', 'copy', 'cut', 'delete', 'split', 'insertCodeCellAbove', 'insertCodeCellBelow',
  'insertMarkdownCellAbove', 'insertMarkdownCellBelow', 'changeToCode', 'changeToMarkdown', 'edit', 'quitEdit'].map(name => 'notebook.cell.' + name);
const keys = [...['joinSelected', 'paste', 'pasteAbove', 'insertCodeCellAtTop', 'insertMarkdownCellAtTop', 'insertCodeCellAboveAndFocusContainer', 'insertCodeCellBelowAndFocusContainer',
  'executeAndSelectBelow', 'executeAndInsertBelow'].map(name => 'notebook.cell.' + name),
  'notebook.fold', 'notebook.unfold', 'notebook.focusTop', 'notebook.focusBottom', 'notebook.focusNextEditor', 'notebook.focusPreviousEditor', 'notebook.quitEditAllCells', 'undo', 'undo', 'undo', 'redo'];

/** The list of cells here does not notice that a selection opens a section, so only those without a selected cell fold. */
function shut(cells, fold, ranges) {
  const level = ([language, text]) => language === 'markdown' && /^#+/.exec(text)?.[0].length || 9;
  const chosen = ranges.flatMap(([start, end]) => Array.from({ length: end - start }, (_, index) => start + index));
  return fold.filter(at => {
    const next = cells.findIndex((other, index) => index > at && level(other) <= level(cells[at])), end = next < 0 ? cells.length : next;
    return !chosen.some(index => index > at && index < end);
  });
}

const cell = name => 'notebook.cell.' + name;
const five = [['markdown', '# header a'], ['rust', 'var b = 1;'], ['markdown', '# header b'], ['rust', 'var b = 2;'], ['rust', 'var c = 3;']];
const code = 'abcde'.split('').map((name, index) => ['python', `var ${name} = ${index + 1};`]);
const texts4 = [['markdown', '# header 1'], ['markdown', 'paragraph 1'], ['markdown', 'paragraph 2'], ['markdown', 'paragraph 3']];
// From cellOperations.test.ts, notebookClipboard.test.ts and notebookUndoRedo.test.ts.
const known = [
  { cells: five, at: [1, [1, 2]], steps: [cell('moveDown'), cell('moveUp'), cell('moveUp'), cell('moveUp')] },
  { cells: five, at: [1, [0, 2]], steps: [cell('moveDown'), 'undo'] },
  { cells: five, at: [0, [0, 1]], fold: [0, 2], steps: [cell('moveDown')] },
  { cells: five, at: [1, [1, 2]], steps: [cell('copyDown'), 'undo', 'redo'] },
  { cells: five, at: [0, [0, 1]], steps: [[cell('copyDown'), 1]] },
  { cells: five, at: [1, [0, 2]], steps: [cell('copyDown'), cell('copyUp')] },
  { cells: five, at: [0, [0, 1]], fold: [0, 2], steps: [cell('copyDown')] },
  { cells: five, at: [3, [3, 4]], steps: [cell('joinBelow'), 'undo'] },
  { cells: five, at: [3, [3, 4]], steps: [[cell('joinAbove'), 4]] },
  { cells: code.slice(0, 3), at: [1, [0, 2]], steps: [cell('joinBelow')] },
  { cells: code.slice(0, 3), at: [2, [1, 3]], steps: [cell('joinAbove')] },
  { cells: code.slice(0, 3), at: [0, [0, 1]], steps: [cell('delete'), 'undo'] },
  { cells: code.slice(0, 3), at: [0, [0, 2]], steps: [cell('delete')] },
  { cells: code.slice(0, 3), at: [0, [0, 1]], steps: [[cell('delete'), 2]] },
  { cells: code, at: [0, [0, 1], [3, 5]], steps: [[cell('delete'), 1]] },
  { cells: code.slice(0, 3), at: [2, [2, 3]], steps: [cell('delete')] },
  { cells: code.slice(0, 4), at: [0, [0, 1], [3, 4]], steps: [cell('delete')] },
  { cells: code, at: [1, [1, 2], [3, 5]], steps: [cell('delete')] },
  { cells: five, at: [1, [1, 2]], steps: [[cell('changeToMarkdown'), 1]] },
  { cells: five, at: [1, [0, 2]], steps: [cell('changeToMarkdown'), cell('changeToCode')] },
  { cells: five, at: [1, [1, 2]], steps: [cell('split')], typing: [[0, 4]] },
  { cells: five, at: [1, [1, 2]], steps: [cell('split')], typing: [[0, 0]] },
  { cells: five, at: [1, [1, 2]], steps: [cell('split')], typing: [[0, 10]] },
  { cells: five, at: [1, [1, 2]], steps: [cell('insertCodeCellAbove'), cell('insertMarkdownCellBelow')] },
  { cells: texts4, at: [0, [0, 2]], steps: [cell('cut'), 'undo', cell('paste')] },
  { cells: texts4, at: [0, [0, 2]], steps: [[cell('cut'), 2], cell('pasteAbove')] },
  { cells: texts4, at: [3, [3, 4]], steps: [cell('cut'), cell('paste'), 'undo'] },
  { cells: [...five, ['markdown', '# header d'], ['rust', 'var e = 4;']], at: [0, [0, 1]], fold: [0, 2], steps: [cell('cut'), 'undo'] },
  { cells: [...five, ['markdown', '# header d'], ['rust', 'var e = 4;']], at: [0, [0, 1]], fold: [0, 2], steps: [cell('copy'), 'notebook.focusBottom', cell('paste')] },
  // From cellDnd.test.ts.
  ...[
    [0, [[0, 1]], 'drop 0 1 below'], [1, [[1, 3]], 'drop 1 3 below'], [2, [[2, 4]], 'drop 3 0 above'], [0, [[0, 1], [2, 3]], 'drop 0 3 below'],
    [1, [[1, 2], [3, 4]], 'drop 1 0 above'], [0, [[0, 1], [3, 4]], 'drop 0 1 below'], [1, [[1, 2], [3, 4]], 'drop 1 1 above'],
  ].map(([focus, ranges, step]) => ({ cells: code.slice(0, 4), at: [focus, ...ranges], steps: [step] })),
];

function* given() {
  yield* known;
  for (const seed of some('CONFORM_CELLS', '1,40')) {
    const roll = dice(seed * 7919), size = 1 + roll(6), start = roll(texts.length);
    const cells = Array.from({ length: size }, (_, index) => texts[(start + index * (1 + roll(2))) % texts.length]);
    const first = roll(size), end = first + 1 + roll(Math.min(3, size - first)), focus = first + roll(end - first);
    const ranges = [[first, end]];
    if (end + 1 < size && roll(3) === 0) ranges.push([end + 1, end + 2]);
    const fold = shut(cells, roll(3) === 0 ? cells.flatMap(([language, text], index) => language === 'markdown' && text.startsWith('#') && roll(2) ? [index] : []) : [], ranges);
    const lines = cells[focus][1].split('\n'), place = () => { const line = roll(lines.length); return [line, roll(lines[line].length + 1)]; };
    const typing = roll(3) === 0 ? Array.from({ length: 1 + (roll(3) === 0) }, place) : undefined;
    // Who types in a cell has only that one selected.
    if (typing) ranges.splice(0, 9, [focus, focus + 1]);
    const steps = Array.from({ length: 1 + roll(4) }, () => roll(5) === 0 ? [both[roll(both.length)], 0] : [...both, ...keys][roll(both.length + keys.length)]);
    yield { cells, at: [focus, ...ranges], ...(fold.length && { fold }), ...(typing && { typing }), steps };
  }
  for (const seed of some('CONFORM_DROPS', '1,20')) {
    const roll = dice(seed * 104729), size = 2 + roll(5), cells = Array.from({ length: size }, () => texts[roll(texts.length)]);
    const first = roll(size), end = first + 1 + roll(size - first), ranges = [[first, end]];
    if (end + 1 < size && roll(2)) ranges.push([end + 1, end + 2]);
    const fold = shut(cells, roll(2) ? cells.flatMap(([language, text], index) => language === 'markdown' && text.startsWith('#') && roll(2) ? [index] : []) : [], ranges);
    const steps = Array.from({ length: 1 + roll(2) }, () => ['drop', roll(size), roll(size), ['above', 'below'][roll(2)], ...(roll(3) ? [] : ['copy'])].join(' '));
    yield { cells, at: [first + roll(end - first), ...ranges], ...(fold.length && { fold }), steps: roll(2) ? [...steps, 'undo'] : steps };
  }
}

tell(given()).catch(error => { console.error(error); process.exit(1); });
