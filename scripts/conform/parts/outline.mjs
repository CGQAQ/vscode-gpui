// The outline of a notebook: what the text of a cell gives, and which entries
// show in the view, in Go to Symbol and above the editor.
import purify from 'vs/base/browser/dompurify/dompurify.js';
import { Event } from 'vs/base/common/event.ts';
import { URI } from 'vs/base/common/uri.ts';
import { createTextBuffer } from 'vs/editor/common/model/textModel.ts';
import { DefaultEndOfLine } from 'vs/editor/common/model.ts';
import { getMarkdownHeadersInCell } from 'vs/workbench/contrib/notebook/browser/viewModel/foldingModel.ts';
import { NotebookCellOutlineDataSource } from 'vs/workbench/contrib/notebook/browser/viewModel/notebookOutlineDataSource.ts';
import { NotebookOutlineEntryFactory } from 'vs/workbench/contrib/notebook/browser/viewModel/notebookOutlineEntryFactory.ts';
import { NotebookBreadcrumbsProvider, NotebookOutlinePaneProvider, NotebookQuickPickProvider } from 'vs/workbench/contrib/notebook/browser/contrib/outline/notebookOutline.ts';
import { CellKind } from 'vs/workbench/contrib/notebook/common/notebookCommon.ts';
import { dice, some } from './dice.mjs';

// Without a page there is nothing to clean. Names of headings only lose their tags.
Object.assign(purify, { addHook() {}, removeAllHooks() {}, sanitize: text => String(text).replace(/<[^>]*>/g, '') });

const symbols = new Map();
const factory = () => new NotebookOutlineEntryFactory({ getCellExecution() {} }, { getOrCreate: async id => ({ getTopLevelSymbols: () => symbols.get(id) }) },
  { createModelReference: async uri => ({ object: { textEditorModel: uri.path }, dispose() {} }) });
function cell([language, text], index) {
  const { textBuffer } = createTextBuffer(text, DefaultEndOfLine.LF);
  return { id: String(index), uri: URI.from({ scheme: 'cell', path: String(index) }), cellKind: language === 'markdown' ? CellKind.Markup : CellKind.Code, language, textBuffer, getText: () => text, getAlternativeId: () => 1 };
}

/** The highest heading for folding, 7 without one, and the entries of the cell. */
function read(text) {
  const entries = factory().getOutlineEntries(cell(['markdown', text], 0), 0);
  return { text, level: Math.min(7, ...[...getMarkdownHeadersInCell(text)].map(({ depth }) => depth)), entries: entries.map(({ level, label }) => [level, label]) };
}

/** Symbols as [name, children]. The kind is not in the lists. */
const symbol = ([name, ...children]) => ({ name, kind: 11, range: { startLineNumber: 1, startColumn: 1, endLineNumber: 1, endColumn: 2 }, children: children.map(symbol) });
async function book({ cells, focus, on = [] }) {
  symbols.clear();
  cells.forEach(([, , ...items], index) => symbols.set(String(index), items.map(symbol)));
  const viewCells = cells.map(cell), settings = {
    'notebook.outline.showMarkdownHeadersOnly': on.includes('headings'), 'notebook.outline.showCodeCells': on.includes('code'), 'notebook.outline.showCodeCellSymbols': on.includes('symbols'),
    'notebook.gotoSymbols.showAllSymbols': on.includes('all'), 'notebook.breadcrumbs.showCodeCells': on.includes('crumbs'),
  };
  const configuration = { getValue: key => settings[key], onDidChangeConfiguration: Event.None };
  const editor = { hasModel: () => true, textModel: { uri: URI.file('/a') }, getLength: () => viewCells.length, getViewModel: () => ({ viewCells }), cellAt: index => viewCells[index], getFocus: () => ({ start: focus, end: focus + 1 }) };
  const source = new NotebookCellOutlineDataSource(editor, { read: () => [] }, configuration, factory());
  await source.computeFullSymbols({ isCancellationRequested: false });
  const view = new NotebookOutlinePaneProvider({ object: source }, configuration), pane = [];
  const add = (entries, depth) => { for (const entry of view.getChildren({ children: entries })) { pane.push([depth, entry.label]); add([...entry.children], depth + 1); } };
  add(source.entries, 0);
  const themes = { getFileIconTheme: () => ({ hasFileIcons: false }) };
  return {
    cells, focus, on, pane, active: view.getActiveEntry()?.label ?? null,
    list: new NotebookQuickPickProvider({ object: source }, configuration, themes).getQuickPickElements().map(({ ariaLabel }) => ariaLabel),
    crumbs: new NotebookBreadcrumbsProvider({ object: source }, configuration).getBreadcrumbElements().map(({ label }) => label),
  };
}

const texts = [
  // From notebookOutline.test.ts and notebookFolding.test.ts.
  '', '   ', '# *hello* `world`', '# H\n- a', '# Hellö & Hällo', '# bo<i>ld</i>', '  的时代   ', '+++++[]{}--)(0  ', '+++++[]{}--)(0 Hello **&^ ', '!@#$\n Überschrïft', 'foo\n # h1', '## h2 \n# h1',
  '# header 1', '## header 2.1\n# header 3', 'body', 'var e = 7;',
  // The rest is new.
  '#', '#\n\ntext', '#no space', '####### seven', '###### six ######', '# closed #', '# a \\# b', 'Title\n===', 'Title\n---', 'two\nlines\n---', 'text\n\n---', '- item\n---', '> # quoted', '- # in a list', '1. one\n   # inside',
  '    # indented', '   # three spaces', '```\n# in code\n```', '```\n# in code\n```\n## after', '~~~py\n# in code\n~~~', '``` \n# never closed', 'text\n# right after', '# one\n## two\n### three\n## two again', '<h1>Big</h1>', '<h2 class="a">Some <b>bold</b></h2>\ntext',
  'text <h3>inside</h3> of a line', '<h1>\nBig\n</h1>', '<div>\n<h2>In a block</h2>\n</div>', '<h1>HTML</h1>\n\n## Markdown', '# [link](https://example.com)', '# ![image](a.png)', '# ![image](a.png) and text', '# <a id="x"></a>Anchor', '# a&nbsp;b &lt;c&gt; &amp; &copy;',
  '# ~~gone~~ *one* __two__ ***three***', '# https://example.com/a_b_c', '# <https://example.com>', '# a\\*b\\_c', '# $x^2$ and `y`', '# 1 < 2 > 1', '# "quotes" and \'more\'', '# :smile: 😀', '#\ttab', '# a  b   c', '# a | b', '| a | b |\n|---|---|\n| 1 | 2 |', '- first\n- second', '* * *', '1. number', '> quote',
  '**bold** text', '[link](https://example.com) text', '`code` text', '```js\nlet a = 1;\n```', '![image](a.png)', '<img src="a.png">', '<!-- comment -->', '<!-- comment -->\n# after', '\n\n  second line', '[ref]: https://example.com\n# after', '# [text][ref]\n\n[ref]: https://example.com', '- [ ] task', 'a  \nb', 'a\\\nb',
  'line *one\nline* two\n---', '# trailing\\', '#  &#35; number', '\\# not a heading', '# a\r\n## b\r\n', 'ab\n==', 'a\n=', '---\ntitle: x\n---\n# y', '# <!-- c --> d', '# end <br> of', '$$\na\n$$\n# b', '# f(x) = x_1 + x_2', '# snake_case_name and __init__', '# 100% & more; done', '# a — b…',
];
const cases = [
  // From notebookOutlineViewProviders.test.ts.
  { cells: [['markdown', '# h1'], ['python', '# code cell 2'], ['markdown', '## h2'], ['python', '# code cell 3', ['var2', ['var3']]], ['markdown', 'plaintext']], focus: 3, on: ['headings', 'symbols', 'all', 'crumbs'] },
  ...[[], ['headings'], ['headings', 'code'], ['headings', 'code', 'symbols', 'all']].map(on => ({ cells: [['markdown', '# h1'], ['markdown', 'plaintext'], ['python', '# code cell 2', ['var2']], ['python', '# code cell 3']], focus: 2, on })),
];
for (const seed of some('CONFORM_OUTLINE', '1,20')) {
  const roll = dice(seed * 7919);
  const parts = [['markdown', '# One'], ['markdown', '## Two'], ['markdown', 'text'], ['markdown', '### Three\n# Again'], ['python', 'first = 1', ['f', ['g']], ['h']], ['python', 'second()'], ['markdown', '#### Four'], ['python', ''], ['markdown', '## Six\n## Seven\ntext']];
  const cells = Array.from({ length: 2 + roll(6) }, () => parts[roll(parts.length)]);
  cases.push({ cells, focus: roll(cells.length), on: ['headings', 'code', 'symbols', 'all', 'crumbs'].filter(() => roll(3)) });
}
async function main() {
  const books = [];
  for (const item of cases) books.push(await book(item));
  console.log(JSON.stringify({ books, cases: texts.map(read) }));
  process.exit();
}
main();
