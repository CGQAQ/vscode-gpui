// Random inputs for replay.cjs. fuzz.mjs OUT KIND COUNT SEED
import { writeFileSync } from 'node:fs';
const [out, group, count, seed] = process.argv.slice(2);
let state = +seed || 1;
const random = n => {
  state = state + 0x6d2b79f5 | 0;
  let t = Math.imul(state ^ state >>> 15, 1 | state);
  t = t + Math.imul(t ^ t >>> 7, 61 | t) ^ t;
  return Math.floor(((t ^ t >>> 14) >>> 0) / 2 ** 32 * n);
};
const pick = list => list[random(list.length)];
const a = (prefix, names) => names.split(' ').map(n => prefix + n);
const groups = {
  snippets: [],
  lines: [...a('editor.action.', 'copyLinesUpAction copyLinesDownAction duplicateSelection moveLinesUpAction moveLinesDownAction sortLinesAscending sortLinesDescending removeDuplicateLines trimTrailingWhitespace deleteLines indentLines outdentLines insertLineBefore insertLineAfter joinLines transpose transposeLetters reverseLines transformToUppercase transformToLowercase transformToTitlecase transformToSnakecase transformToCamelcase transformToPascalcase transformToKebabcase indentationToSpaces indentationToTabs insertFinalNewLine moveCarretLeftAction moveCarretRightAction'), 'deleteAllLeft', 'deleteAllRight', 'deleteInsideWord', 'outdent', 'tab', 'lineBreakInsert', 'deleteLeft', 'deleteRight'],
  words: ['deleteWordStartLeft', 'deleteWordEndLeft', 'deleteWordLeft', 'deleteWordStartRight', 'deleteWordEndRight', 'deleteWordRight', 'deleteWordPartLeft', 'deleteWordPartRight', 'cursorWordPartLeft', 'cursorWordPartRight', 'cursorWordPartLeftSelect', 'cursorWordPartRightSelect', 'deleteInsideWord',
    ...a('cursorWord', 'StartLeft EndLeft Left StartLeftSelect EndLeftSelect LeftSelect StartRight EndRight Right StartRightSelect EndRightSelect RightSelect AccessibilityLeft AccessibilityRight AccessibilityLeftSelect AccessibilityRightSelect')],
  cursors: [...a('editor.action.', 'insertCursorAbove insertCursorBelow insertCursorAtEndOfEachLineSelected addSelectionToNextFindMatch addSelectionToPreviousFindMatch moveSelectionToNextFindMatch moveSelectionToPreviousFindMatch selectHighlights addCursorsToBottom addCursorsToTop'), 'expandLineSelection', 'cursorUndo', 'cursorRedo', 'removeSecondaryCursors', 'cancelSelection',
    ...a('cursor', 'Left LeftSelect Right RightSelect Up UpSelect Down DownSelect Home HomeSelect End EndSelect LineStart LineStartSelect LineEnd LineEndSelect Top TopSelect Bottom BottomSelect')],
  comments: a('editor.action.', 'commentLine addCommentLine removeCommentLine blockComment'),
  smart: a('editor.action.smartSelect.', 'expand expand shrink'),
  brackets: a('editor.action.', 'jumpToBracket selectToBracket removeBrackets'),
  indents: [...a('editor.action.', 'reindentlines reindentselectedlines moveLinesUpAction moveLinesDownAction'), 'tab', 'outdent'],
};
const plain = ['', 'one', 'one two three\n    four five\n\n\tsix  seven \n  eight', 'beta 2\nalpha 10\nBeta 2\n\nalpha 9\nalpha 10\n', 'fooBar foo_bar FOO-bar\nHTTPServer2Go parseURL\n  _private $dollar x', 'a.b(c, d); e += "f g";\n\tif (x) {\n\t\ty();\n\t}\n', 'über straße Éa\n日本語 テキスト\n😀 emoji 👨‍👩‍👧 end\nx', '  \n\t\n   x   \ny\t \n', 'foo bar foo\nfoobar Foo foo\nbar', 'same\nsame\nother\nsame\n'];
const code = ['function f(a, b) {\n    if (a) {\n        g(b);\n    } else {\n        h([a, b]);\n    }\n    return a;\n}\n', 'a();\n  b();\n\n// c\n//d\n  // e\nf();', '/* a */ b\n  c /* d\n e */ f\n', 'x = {\ny: 1,\nz: [\n1,\n2\n]\n}\nif (a)\nb();\nc();\n', '\tfoo(1, (2 + 3), [4]);\n\t{ bar }\n)('];
// Snippets with fields, and keys that go through them.
const inside = [];
const many = (count, make) => Array.from({ length: count }, make);
const field = depth => {
  const free = [1, 1, 1, 2, 2, 3, 4].filter(n => !inside.includes(n)), n = pick(inside.length ? [...free, 5 + inside.length] : free);
  const nested = () => { inside.push(n); const text = `\${${n}:${body(depth + 1)}}`; inside.pop(); return text; };
  return pick([() => '$' + n, () => '$' + n, () => `\${${n}:${pick(['x', 'foo', 'a b'])}}`, nested, () => `\${${n}|one,two|}`, () => depth ? 'k' : '$0', () => '$TM_LINE_NUMBER'])();
};
const body = depth => many(depth ? random(3) : 1 + random(5), () => pick([() => field(depth), () => field(depth), () => pick(['a', '(', ')', ' = ', ', ', ';']), () => depth ? 'k' : pick(['\n', '\n\t', '\t'])])()).join('');
const insert = () => ({ run: 'editor.action.insertSnippet', args: { snippet: body(0) } });
const key = () => pick([() => ({ run: 'jumpToNextSnippetPlaceholder' }), () => ({ run: 'jumpToNextSnippetPlaceholder' }), () => ({ run: 'jumpToPrevSnippetPlaceholder' }), insert,
  () => ({ run: 'type', args: { text: pick(['v', 'w', ' ']) } }), () => ({ run: 'deleteLeft' })])();
const texts = ['comments', 'brackets', 'indents', 'smart'].includes(group) ? code : plain;
const script = { comments: { lineComment: '//', blockComment: ['/*', '*/'] }, brackets: [['{', '}'], ['[', ']'], ['(', ')']],
  indentationRules: { decreaseIndentPattern: { regex: '^((?!.*?/\\*).*\\*/)?\\s*[\\}\\]].*$', flags: '' }, increaseIndentPattern: { regex: '^((?!//).)*(\\{[^}"\'`]*|\\([^)"\'`]*|\\[[^\\]"\'`]*)$', flags: '' } } };
const list = [];
for (let i = 0; i < +count; i++) {
  const text = pick(texts), lines = text.split('\n');
  const place = () => { const line = random(lines.length); return [line, random(lines[line].length + 1)]; };
  const selections = Array.from({ length: pick([1, 1, 2, 3]) }, () => { const from = place(); return [...from, ...random(2) ? from : place()]; });
  // Cursors that touch would be one.
  const apart = selections.filter((a, n) => selections.slice(0, n).every(b => {
    const [[s, e], [t, f]] = [a, b].map(p => [p.slice(0, 2), p.slice(2)].sort((x, y) => x[0] - y[0] || x[1] - y[1]));
    const before = (x, y) => x[0] < y[0] || x[0] === y[0] && x[1] < y[1];
    return before(e, t) || before(f, s);
  }));
  const own = groups[group], length = group === 'snippets' ? 2 + random(7) : ['cursors', 'smart'].includes(group) ? 1 + random(5) : 1 + random(2);
  const next = n => group !== 'snippets' ? { run: pick(own) } : n ? key() : insert();
  const steps = many(length, (_, n) => ({ ...!n && { from: apart }, ...next(n) }));
  list.push({ name: group + ' ' + i, language: texts === code ? 'script' : 'plaintext', rules: texts === code ? script : {}, tabs: pick([{ size: 4, indent: 4, spaces: true }, { size: 4, indent: 4, spaces: false }, { size: 2, indent: 2, spaces: true }]), options: {}, text, steps });
}
writeFileSync(out, JSON.stringify(list));
