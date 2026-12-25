// What accepting a suggestion does to the text. Everything is checked before
// the native editor gets it, because a wrong position must not change a file.
import { PositionOffsetTransformer } from 'vs/editor/common/core/text/positionToOffset.js';
import { CompletionItemInsertTextRule as Rule } from 'vs/editor/common/languages.js';
import { SnippetParser } from 'vs/editor/contrib/snippet/browser/snippetParser.js';
import { absoluteTabstops, asWritten, expandSnippet } from './snippets.mjs';
import { mostText } from './text-encoding.mjs';
import { EditPositions } from './text-edits.mjs';
import { trackedSpans } from './tracked-edits.mjs';

const maxEdits = 2000;

/**
 * `before` and `after` count the units around each cursor that make room for
 * the suggestion. If there are none, it replaces what is selected. `asked` is
 * where the additional edits counted from.
 */
export function completionEdit({ text: source, path, selections, item, before, after, asked, snippetContext, clipboard }) {
  const positions = new EditPositions(source);
  const newline = source.includes('\r\n') ? '\r\n' : '\n';
  const offset = (line, column) => positions.offset(line, column, 'completion');
  const { insertText, insertTextRules: rules = 0, additionalTextEdits: additional = [] } = item;
  if (typeof insertText !== 'string') throw new Error('Invalid completion text');
  if (additional.length > maxEdits) throw new Error('Too many completion edits');
  // Ordinary text follows the indentation of its line like a snippet does.
  const snippet = !!(rules & Rule.InsertAsSnippet);
  const template = snippet ? insertText : SnippetParser.escape(insertText);
  const at = ({ line, character }) => offset(line + 1, character + 1);
  const around = ([anchor, position]) => {
    const caret = at(position), other = at(anchor);
    const selected = [Math.min(caret, other), Math.max(caret, other)];
    if (!before && !after) return { caret, selected, start: selected[0], end: selected[1] };
    return { caret, selected, start: caret - before, end: caret + after };
  };
  const main = around(selections[0]);
  const { lineNumber } = positions.getPosition(main.caret);
  if (before < 0 || after < 0 || main.caret - before < 0 || positions.getPosition(main.caret - before).lineNumber !== lineNumber ||
      main.caret + after > source.length || positions.getPosition(main.caret + after).lineNumber !== lineNumber) {
    throw new Error('Completion range does not contain the cursor');
  }
  const near = [source.slice(main.caret - before, main.caret), source.slice(main.caret, main.caret + after)];
  const deadline = performance.now() + 100;
  const edits = selections.map((selection, cursorIndex) => {
    let { start, caret, end, selected } = cursorIndex ? around(selection) : main;
    // Other cursors only replace the same text.
    if (before && source.slice(start, caret) !== near[0]) start = caret;
    if (after && source.slice(caret, end) !== near[1]) end = caret;
    const context = {
      ...snippetContext(positions, path, start, start, caret), selectedText: source.slice(...selected), cursorIndex, clipboard, deadline,
    };
    if (rules & Rule.KeepWhitespace) Object.assign(context, asWritten);
    return { start, end, cursorIndex, ...expandSnippet(template, context) };
  });
  const moved = selections[0][1].character - asked.character;
  for (const { range, text } of additional) {
    const same = range.startLineNumber === asked.line + 1 && range.startColumn > asked.character + 1;
    const shift = same ? moved : 0;
    edits.push({
      start: offset(range.startLineNumber, range.startColumn + shift),
      end: offset(range.endLineNumber, range.endColumn + (range.endLineNumber === range.startLineNumber ? shift : 0)), text,
    });
  }
  let size = 0;
  for (const { text } of edits) {
    if (typeof text !== 'string' || !text.isWellFormed() || text.includes('\0')) throw new Error('Invalid completion text');
    size += text.length;
    if (size > mostText) throw new Error('Completion edits are too large');
  }
  edits.sort((a, b) => a.start - b.start || a.end - b.end);
  let text = '', cursor = 0, lastInsertion;
  const ends = [], tabstops = [];
  for (const edit of edits) {
    if (edit.start < cursor || edit.end < edit.start || edit.end === lastInsertion) {
      throw new Error('Overlapping or invalid completion edits');
    }
    text += source.slice(cursor, edit.start);
    if (edit.cursorIndex !== undefined && snippet) tabstops.push(...absoluteTabstops(edit.tabstops, text, text.length, edit.cursorIndex) ?? []);
    text += edit.text.replace(/\r\n|\r|\n/g, newline);
    if (edit.cursorIndex !== undefined) ends[edit.cursorIndex] = text.length;
    if (edit.start === edit.end) lastInsertion = edit.start;
    cursor = edit.end;
  }
  text += source.slice(cursor);
  if (Buffer.byteLength(text) > mostText) throw new Error('Completion result is too large');
  const result = new PositionOffsetTransformer(text);
  const [position, ...others] = ends.map(end => {
    const { lineNumber, column } = result.getPosition(end);
    return { line: lineNumber - 1, character: column - 1 };
  });
  const spans = trackedSpans(source, edits.map(edit => ({ ...edit, forceMoveMarkers: false })));
  return { text, position, spans, ...others.length && { others }, ...tabstops.length && { tabstops } };
}
