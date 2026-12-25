// The search in a notebook: which match is the current one after each step.
import { dice, some } from './dice.mjs';
import { tell } from './notebook.mjs';

const headers = [['markdown', '# header 1'], ['markdown', 'paragraph 1'], ['markdown', 'paragraph 2']];
const long = [['markdown', '# header 1'], ['markdown', 'paragraph 1.1'], ['markdown', 'paragraph 1.2'], ['markdown', 'paragraph 1.3'], ['markdown', 'paragraph 2']];
const cell = name => 'notebook.cell.' + name;
// From find.test.ts.
const known = [
  { cells: headers, at: [0, [0, 1]], steps: [{ text: '1' }, 'next', 'next', 'next', cell('insertMarkdownCellBelow'), 'previous'] },
  { cells: long, at: [0, [0, 1]], steps: [{ text: '1' }, 'next', 'next', 'next', cell('delete'), 'next'] },
  { cells: long, at: [2, [2, 3]], steps: [{ text: '1' }, 'next', cell('cut'), 'previous', 'undo'] },
  { cells: headers, at: [0, [0, 1]], steps: [{ text: '1' }, { text: '3' }, { text: '1' }, 'next'] },
  { cells: headers, at: [0, [0, 1]], steps: [{ text: 'para' }, 'next', 'next', { text: 'paragraph' }, { text: 'h' }] },
];
const parts = [['python', 'one two one\nTwo = one_two'], ['markdown', '# One\none, two'], ['python', 'three'], ['rust', 'let one = 1; // one'], ['markdown', 'two'], ['python', '']];
const queries = [{ text: 'one' }, { text: 'two' }, { text: 'One', case: true }, { text: 'one', word: true }, { text: 'o.e|t', regex: true }, { text: 'e$', regex: true }, { text: '[' , regex: true }, { text: 'none' }, { text: '' }, { text: 'one', only: 'code' }, { text: 'two', only: 'markup' }, { text: 'one', scope: true }];
const others = ['next', 'next', 'next', 'previous', 'previous', 'notebook.focusTop', 'notebook.focusBottom', cell('delete'), cell('moveDown'), cell('insertCodeCellAbove'), 'undo'];
function* given() {
  yield* known;
  for (const seed of some('CONFORM_FIND', '1,25')) {
    const roll = dice(seed * 7919), size = 1 + roll(5), focus = roll(size);
    const cells = Array.from({ length: size }, () => parts[roll(parts.length)]);
    const steps = Array.from({ length: 2 + roll(5) }, () => roll(3) ? others[roll(others.length)] : queries[roll(queries.length)]);
    yield { cells, at: [focus, [focus, Math.min(size, focus + 1 + roll(2))]], steps: [queries[roll(queries.length)], ...steps] };
  }
}
tell(given()).catch(error => { console.error(error); process.exit(1); });
