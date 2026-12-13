import { PositionOffsetTransformer } from 'vs/editor/common/core/text/positionToOffset.js';

// Reuse the line index for repeated pointer movement over the same snapshot.
const offsets = new WeakMap();

// VS Code asks all matching evaluatable-expression providers and uses the
// first result in selector order. An explicit refusal is meaningful. Only
// fall back to a bare identifier when no provider matched this document.
export async function debugExpression(doc, { lineNumber, column }, handles, provide) {
  let index = offsets.get(doc);
  if (!index || index.text !== doc.text) {
    index = new PositionOffsetTransformer(doc.text);
    offsets.set(doc, index);
  }
  const length = index.getLineLength(lineNumber);
  if (!Number.isSafeInteger(length) || !length) return;
  const start = index.getOffset({ lineNumber, column: 1 });
  const line = doc.text.slice(start, start + length);
  const boundary = col => Number.isSafeInteger(col) && col >= 1 && col <= line.length + 1 &&
    !/[\uDC00-\uDFFF]/.test(line[col - 1]);
  if (!boundary(column)) return;
  // A keyboard hover can place the caret immediately after the final word.
  const hit = Math.min(column, length);
  if (!handles.length) {
    for (const match of line.matchAll(/[$\u200C\u200D\p{ID_Continue}]+/gu)) {
      const expression = match[0];
      const startColumn = match.index + 1;
      const endColumn = startColumn + expression.length;
      if (startColumn > hit) break;
      if (endColumn <= hit) continue;
      if (!/^[$_\p{ID_Start}]/u.test(expression) || expression.length > 1024) return;
      // Never manufacture a member access, index, invocation or assignment.
      if (/(?:\.|::|->)\s*$/.test(line.slice(0, match.index)) ||
          /^\s*\(/.test(line.slice(endColumn - 1))) return;
      return { expression, range: { startLineNumber: lineNumber, endLineNumber: lineNumber, startColumn, endColumn } };
    }
    return;
  }
  const results = await Promise.allSettled(handles.map(provide));
  for (const result of results) {
    if (result.status !== 'fulfilled' || !result.value?.range) continue;
    const { range } = result.value;
    const { startColumn, endColumn } = range;
    if (range.startLineNumber !== lineNumber || range.endLineNumber !== lineNumber ||
        !boundary(startColumn) || !boundary(endColumn) || startColumn > hit || endColumn <= hit) continue;
    const expression = result.value.expression || line.slice(startColumn - 1, endColumn - 1);
    if (typeof expression === 'string' && expression.trim() && expression.length <= 1024 &&
        expression.isWellFormed() && !/[\u0000-\u001f\u007f]/.test(expression)) return { expression, range };
  }
}

// Adapters return plain text. Keep Markdown and links inert even if the
// value contains newlines and its own triple-backtick fences.
export function hoverMarkdown(expression, value, type) {
  if (typeof value !== 'string') return;
  const clean = (text, limit) => (text.length > limit ? text.slice(0, limit) + '…' : text)
    .toWellFormed().replace(/[\u0000-\u0009\u000b-\u001f\u007f-\u009f\u2028-\u202e\u2066-\u2069]/g, ' ');
  const hint = typeof type === 'string' && type ? ': ' + clean(type, 128) : '';
  const text = clean(expression, 256) + hint + ' = ' + clean(value, 4096);
  let width = 3;
  for (const match of text.matchAll(/`+/g)) width = Math.max(width, match[0].length + 1);
  const fence = '`'.repeat(width);
  return fence + '\n' + text + '\n' + fence;
}
