// Suggestions that change text elsewhere than at the cursor. What they change
// and how they look follows Code OSS (inlineSuggestionItem.ts, inlineEditsView.ts).
import { commonPrefixLength, commonSuffixLength, splitLines } from 'vs/base/common/strings.js';
import { LineReplacement } from 'vs/editor/common/core/edits/lineEdit.js';
import { StringEdit, StringReplacement } from 'vs/editor/common/core/edits/stringEdit.js';
import { TextEdit, TextReplacement } from 'vs/editor/common/core/edits/textEdit.js';
import { Position } from 'vs/editor/common/core/position.js';
import { Range } from 'vs/editor/common/core/range.js';
import { StringText } from 'vs/editor/common/core/text/abstractText.js';
import { DEFAULT_WORD_REGEXP, getWordAtText } from 'vs/editor/common/core/wordHelper.js';
import { TextLength } from 'vs/editor/common/core/text/textLength.js';
import { DefaultLinesDiffComputer } from 'vs/editor/common/diff/defaultLinesDiffComputer/defaultLinesDiffComputer.js';
import { RangeMapping, lineRangeMappingFromRangeMappings } from 'vs/editor/common/diff/rangeMapping.js';

const longestWords = 100;
const comparer = new DefaultLinesDiffComputer();
const rules = { ignoreTrimWhitespace: false, computeMoves: false, extendToSubwords: true, maxComputationTimeMs: 50 };
const unified = text => text.replace(/\r\n|\r/g, '\n');
const spot = ({ lineNumber, column }) => ({ line: lineNumber - 1, character: column - 1 });
const span = range => [spot(range.getStartPosition()), spot(range.getEndPosition())];

/** Move a new line to the end of the line before it, and don't replace more letters than needed. */
function reshape(edit, original, alone, text) {
  if (edit.newText.endsWith('\n') && original.endsWith('\n')) {
    edit = new StringReplacement(edit.replaceRange.deltaEnd(-1), edit.newText.slice(0, -1));
    original = original.slice(0, -1);
  }
  if (!alone) return edit;
  if (edit.replaceRange.isEmpty && edit.newText.endsWith('\n') && !edit.newText.startsWith('\n')) {
    const { lineNumber, column } = text.getTransformer().getPosition(edit.replaceRange.start);
    if (lineNumber > 1 && column === 1 && text.getTransformer().getLineLength(lineNumber)) {
      edit = new StringReplacement(edit.replaceRange.delta(-1), '\n' + edit.newText.slice(0, -1));
    }
  }
  const start = commonPrefixLength(original, edit.newText);
  const end = commonSuffixLength(original.slice(start), edit.newText.slice(start));
  if (start + end !== original.length && start + end !== edit.newText.length) return edit;
  return new StringReplacement(edit.replaceRange.deltaStart(start).deltaEnd(-end), edit.newText.slice(start, edit.newText.length - end));
}

/** Only what differs between the old and the new text of a range. */
function compare(text, range, replacement) {
  const modified = new StringText(replacement);
  const { changes } = comparer.computeDiff(splitLines(text.getValueOfRange(range)), splitLines(replacement), rules);
  const inner = changes.flatMap(change => change.innerChanges ?? []);
  return new StringEdit(inner.map(({ originalRange, modifiedRange }) => {
    const start = TextLength.fromPosition(originalRange.getStartPosition()).addToPosition(range.getStartPosition());
    const place = TextLength.ofRange(originalRange).createRange(start);
    const edit = new StringReplacement(text.getTransformer().getOffsetRange(place), modified.getValueOfRange(modifiedRange));
    return reshape(edit, text.getValueOfRange(place), inner.length === 1, text);
  }));
}

/** Whole words instead of some of their letters. */
function grow(replacements, text, fits) {
  const included = letter => letter !== undefined && fits(letter);
  const grown = [];
  for (const { range, text: added } of replacements) {
    const first = text.getLineAt(range.startLineNumber), last = text.getLineAt(range.endLineNumber);
    let start = range.startColumn - 1, end = range.endColumn - 2, before = '', after = '';
    if (included(first[start])) while (included(first[start - 1])) before = first[--start] + before;
    if (included(last[end]) || end < start) while (included(last[end + 1])) after += last[++end];
    let next = new TextReplacement(new Range(range.startLineNumber, start + 1, range.endLineNumber, end + 2), before + added + after);
    if (grown.length && Range.areIntersectingOrTouching(grown.at(-1).range, next.range)) {
      next = TextReplacement.joinReplacements([grown.pop(), next], text);
    }
    grown.push(next);
  }
  return grown;
}

const lengthOf = range => TextLength.ofRange(range).columnCount;

function wordsOf(inner, text, modified) {
  if (inner.length !== 1) return;
  const [{ originalRange, modifiedRange }] = inner;
  if (lengthOf(originalRange) >= longestWords || lengthOf(modifiedRange) >= longestWords) return;
  const replacement = new TextReplacement(originalRange, modified.getValueOfRange(modifiedRange));
  // A change of the indentation needs the whole line.
  if ((replacement.text + text.getValueOfRange(originalRange)).includes('\t')) return;
  const untilSpace = list => grow(list, text, letter => !/^\s$/.test(letter));
  if (originalRange.isEmpty()) {
    const [{ range }] = untilSpace([new TextReplacement(originalRange, '')]);
    if (range.isEmpty() && lengthOf(range) < longestWords) return;
  }
  const words = grow([replacement], text, letter => /^[a-zA-Z]$/.test(letter));
  return words.some(({ range }) => range.isEmpty()) ? untilSpace([replacement]) : words;
}

/**
 * How an edit is shown: `inline` puts letters into the line, `below` puts new
 * lines under one, `cut` marks what goes, `words` shows new words under the
 * old ones, `lines` shows new lines under the old ones, `wide` does so beside
 * them if there is room, and `beside` always.
 */
function lookOf(inner, { originalLines, modifiedLines, words, text, modified, cursor, shifting }) {
  const isInside = ({ originalRange, modifiedRange }) => originalRange.isEmpty() && modifiedRange.startLineNumber === modifiedRange.endLineNumber;
  if (inner.length === 1 && shifting !== 'never' && isInside(inner[0])) {
    const at = inner[0].originalRange.getStartPosition();
    return cursor.isBeforeOrEqual(at) || at.lineNumber < cursor.lineNumber ? 'inline' : 'lines';
  }
  const goes = ({ originalRange, modifiedRange }) => {
    const before = text.getValueOfRange(originalRange), after = modified.getValueOfRange(modifiedRange);
    return !after.trim() && before && (before.length > after.length || before.trim());
  };
  if (inner.every(goes)) return 'cut';
  if (inner.length === 1 && inner[0].originalRange.isEmpty() && !isInside(inner[0]) && shifting === 'always') {
    const { lineNumber, column } = inner[0].originalRange.getStartPosition();
    const ends = column === text.getTransformer().getLineLength(lineNumber) + 1;
    if (ends && modified.getValueOfRange(inner[0].modifiedRange).includes('\n')) return 'below';
  }
  const single = originalLines.length === 1 && modifiedLines.length === 1;
  if (single && words) return 'words';
  if (originalLines.length && modifiedLines.length) return single ? 'lines' : 'wide';
  return 'beside';
}

/** Whether the picture would lie over a line that has the cursor. */
function covers(look, { originalLines, modifiedLines, cursor, shifting }) {
  const line = cursor.lineNumber;
  return shifting !== 'always' && (look === 'words' ? line === originalLines.startLineNumber + 1
    : (look === 'lines' || look === 'wide') && line >= originalLines.endLineNumberExclusive
      && line < modifiedLines.endLineNumberExclusive + modifiedLines.length);
}

/** What a suggestion of an extension changes in a text, or nothing if it changes nothing. */
export function inlineEdit(item, { source, cursor, defaultRange, shifting, insertText }) {
  const text = new StringText(unified(source));
  const inside = position => {
    const lines = text.getTransformer().textLength.lineCount + 1;
    return position.lineNumber > 0 && position.lineNumber <= lines && position.column > 0
      && position.column <= text.getTransformer().getLineLength(position.lineNumber) + 1;
  };
  if (item.jumpToPosition) {
    const at = Position.lift(item.jumpToPosition);
    return inside(at) ? { shown: { look: 'jump', target: [spot(at), spot(at)] } } : undefined;
  }
  const range = Range.lift(item.range ?? defaultRange);
  if (!inside(range.getStartPosition()) || !inside(range.getEndPosition())) return;
  const edit = compare(text, range, unified(insertText));
  if (edit.isEmpty()) return;
  const modified = new StringText(edit.apply(text.value));
  const textEdit = TextEdit.fromStringEdit(edit, text);
  const whole = textEdit.toReplacement(text);
  const lineEdit = LineReplacement.fromSingleTextEdit(whole, text);
  const mappings = lineRangeMappingFromRangeMappings(RangeMapping.fromEdit(textEdit), text, modified);
  const inner = mappings.flatMap(mapping => mapping.innerChanges ?? []);
  const facts = {
    originalLines: lineEdit.lineRange, modifiedLines: lineEdit.toLineEdit().getNewLineRanges()[0],
    words: wordsOf(inner, text, modified), text, modified, cursor: Position.lift(cursor), shifting,
  };
  let look = lookOf(inner, facts);
  if (covers(look, facts)) look = 'beside';
  let { startLineNumber: start } = lineEdit.lineRange, count = lineEdit.lineRange.length, lines = lineEdit.newLines;
  if (look === 'below') {
    // The new lines go on from the end of this one.
    const [{ originalRange, modifiedRange }] = inner;
    [start, count] = [originalRange.startLineNumber, 1];
    lines = splitLines(text.getLineAt(start) + modified.getValueOfRange(modifiedRange));
  }
  const first = (look === 'below' ? start : facts.modifiedLines.startLineNumber) - 1;
  const relative = ([start, end]) => [{ ...start, line: start.line - first }, { ...end, line: end.line - first }];
  const last = edit.replacements.at(-1);
  const moved = edit.replacements.reduce((sum, one) => sum + one.newText.length - one.replaceRange.length, 0);
  return {
    edit,
    // The end of the last change in the new text.
    end: last.replaceRange.endExclusive + moved,
    shown: {
      look, target: span(whole.range),
      start: start - 1, count, lines,
      changes: inner.map(({ originalRange, modifiedRange }) => ({ old: span(originalRange), new: relative(span(modifiedRange)) })),
      words: look === 'words' ? facts.words.map(({ range, text }) => ({ range: span(range), text })) : [],
      // What one insertion adds, with the end of the line it starts on.
      added: look === 'inline' || look === 'below' ? edit.replacements[0].newText : '',
    },
  };
}

const isName = text => new RegExp('^(?:' + DEFAULT_WORD_REGEXP.source + ')$').test(text);

/** The new name of a word, if that is what an edit is about. */
export function renameIn({ edit }, source) {
  const text = new StringText(unified(source));
  const names = new Map();
  for (const { replaceRange, newText } of edit.replacements) {
    const range = text.getTransformer().getRange(replaceRange);
    const line = text.getLineAt(range.startLineNumber);
    const word = getWordAtText(range.startColumn, DEFAULT_WORD_REGEXP, line, 0);
    // Other changes of the same edit don't count.
    if (!word || /\s/.test(newText) || !range.isSingleLine() || range.endColumn > word.endColumn) continue;
    const key = range.startLineNumber + ':' + word.startColumn;
    const name = names.get(key) ?? { word, line: range.startLineNumber, parts: [] };
    name.parts.push({ start: range.startColumn - word.startColumn, end: range.endColumn - word.startColumn, text: newText });
    names.set(key, name);
  }
  const found = [...names.values()].map(({ word, line, parts }) => {
    const changed = parts.reduceRight((all, { start, end, text }) => all.slice(0, start) + text + all.slice(end), word.word);
    return { old: word.word, name: changed, range: new Range(line, word.startColumn, line, word.endColumn) };
  });
  const [first] = found;
  if (!first || !isName(first.name) || found.some(({ old, name }) => old !== first.old || name !== first.name)) return;
  return { old: first.old, name: first.name, position: first.range.getStartPosition(), first: { range: first.range, text: first.name } };
}

/** The new text, with other edits that an extension adds. */
export function applied({ edit, end }, source, others = []) {
  const text = new StringText(unified(source));
  const more = others.map(({ range, text: added }) => new StringReplacement(
    text.getTransformer().getOffsetRange(Range.lift(range)), unified(added ?? '')));
  // The cursor moves with what comes before it.
  const before = more.filter(one => one.replaceRange.endExclusive <= edit.replacements.at(-1).replaceRange.start);
  const shift = before.reduce((sum, one) => sum + one.newText.length - one.replaceRange.length, 0);
  const all = [...edit.replacements, ...more].sort((a, b) => a.replaceRange.start - b.replaceRange.start);
  const result = new StringText(new StringEdit(all).apply(text.value));
  return { text: result.value, position: spot(result.getTransformer().getPosition(end + shift)) };
}
