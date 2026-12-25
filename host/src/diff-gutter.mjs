// `diffEditor/gutter/…`: buttons beside a change of a comparison, or beside
// selected text in one. A command gets the change and the original with it.
import { Range } from 'vs/editor/common/core/range.js';
import { LineRange } from 'vs/editor/common/core/ranges/lineRange.js';
import { TextEdit } from 'vs/editor/common/core/edits/textEdit.js';
import { StringText } from 'vs/editor/common/core/text/abstractText.js';
import { DefaultLinesDiffComputer } from 'vs/editor/common/diff/defaultLinesDiffComputer/defaultLinesDiffComputer.js';
import { DetailedLineRangeMapping } from 'vs/editor/common/diff/rangeMapping.js';
import { resource } from './diff-documents.mjs';

export const gutterMenus = ['diffEditor/gutter/hunk', 'diffEditor/gutter/selection'];

/** What conditions can ask about a comparison. */
export const gutterKeys = ({ original, modified, inline, writable }) => ({
  isInDiffEditor: true, diffEditorInlineMode: !!inline,
  diffEditorOriginalUri: resource(original, 'old').toString(), diffEditorModifiedUri: resource(modified, 'new').toString(),
  diffEditorOriginalWritable: false, diffEditorModifiedWritable: !!writable,
});

/** The letters that differ in the selected text. */
function selected([left, right], selections) {
  const options = { ignoreTrimWhitespace: false, maxComputationTimeMs: 2000, computeMoves: false };
  const { changes } = new DefaultLinesDiffComputer().computeDiff(left.split('\n'), right.split('\n'), options);
  const ranges = selections.map(places => new Range(...places.flat().map(place => place + 1)));
  const found = changes.flatMap(change => change.innerChanges ?? [])
    .filter(inner => ranges.some(range => Range.areIntersecting(inner.modifiedRange, range)));
  if (found.length) return DetailedLineRangeMapping.fromRangeMappings(found);
}

export function gutterArguments({ original, modified }, { texts, lines, selections }) {
  const both = texts.map(text => text.replace(/\r\n?/g, '\n'));
  const [oldStart, oldEnd, newStart, newEnd] = lines.map(line => line + 1);
  const mapping = selections && selected(both, selections) || new DetailedLineRangeMapping(
    new LineRange(oldStart, oldEnd), new LineRange(newStart, newEnd), undefined).withInnerChangesFromLineRanges();
  const [left, right] = both.map(text => new StringText(text));
  const text = new TextEdit(mapping.innerChanges.map(change => change.toTextEdit(right))).apply(left);
  return [{
    mapping: JSON.parse(JSON.stringify(mapping)),
    originalWithModifiedChanges: texts[0].includes('\r\n') ? text.replace(/\n/g, '\r\n') : text,
    originalUri: resource(original, 'old'), modifiedUri: resource(modified, 'new'),
  }];
}
