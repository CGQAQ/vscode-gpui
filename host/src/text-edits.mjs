import { PositionOffsetTransformer } from 'vs/editor/common/core/text/positionToOffset.js';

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

  snippetContext(path, start, end = start) {
    const { lineNumber, column } = this.getPosition(start);
    const first = start - column + 1;
    const currentLine = this.text.slice(first, first + this.getLineLength(lineNumber));
    return {
      path, selectedText: this.text.slice(start, end), lineIndex: lineNumber - 1, currentLine,
      indent: currentLine.slice(0, column - 1).match(/^[ \t]*/)[0],
    };
  }
}
