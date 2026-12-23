import { PositionOffsetTransformer } from 'vs/editor/common/core/text/positionToOffset.js';

/** Formatters often name a line after the last one to mean all of the text.
 * As in VS Code, everything after the end is the end. */
export function withinText(text, edits) {
  if (!edits?.length) return edits;
  const positions = new EditPositions(text), { endLineNumber: last, endColumn } = positions.textLength.toRange();
  const clip = (line, column) => line > last ? [last, endColumn]
    : line >= 1 ? [line, Math.min(column, positions.getLineLength(line) + 1)] : [line, column];
  return edits.map(edit => {
    const [startLineNumber, startColumn] = clip(edit.range.startLineNumber, edit.range.startColumn);
    const [endLineNumber, endColumn] = clip(edit.range.endLineNumber, edit.range.endColumn);
    return { ...edit, range: { startLineNumber, startColumn, endLineNumber, endColumn } };
  });
}

// The upstream transformer clamps invalid coordinates. An extension edit must
// instead land on an exact character boundary in the original snapshot.
export class EditPositions extends PositionOffsetTransformer {
  offset(lineNumber, column, kind = 'edit') {
    if (Number.isInteger(lineNumber) && lineNumber > 0 && Number.isInteger(column) && column > 0 &&
        column <= this.getLineLength(lineNumber) + 1) {
      const index = this.getOffset({ lineNumber, column });
      if (!/[\uDC00-\uDFFF]/.test(this.text[index])) return index;
    }
    throw new Error('Invalid UTF-16 ' + kind + ' position');
  }

  snippetContext(path, start, end = start, active = end) {
    const { lineNumber, column } = this.getPosition(active);
    const first = active - column + 1;
    const currentLine = this.text.slice(first, first + this.getLineLength(lineNumber));
    return {
      path, selectedText: this.text.slice(start, end), lineIndex: lineNumber - 1, currentLine, column,
      indent: this.text.slice(start - this.getPosition(start).column + 1, start).match(/^[ \t]*/)[0],
    };
  }
}
