import { TextDocument } from 'vscode-html-languageservice';
import { regions } from './regions.mjs';

const isEnd = char => char === '\n' || char === '\r';

/** How far a line is indented, in steps. */
function steps(doc, line, tabSize) {
  const [space] = /^[ \t]*/.exec(doc.getText().slice(doc.offsetAt({ line, character: 0 })));
  return Math.floor([...space].reduce((sum, char) => sum + (char === '\t' ? tabSize : 1), 0) / tabSize);
}

/** The edits for the part of a script from `start` to `end`. */
async function script(doc, part, start, end, options) {
  const { format } = await import('./javascript.mjs');
  const { tabSize, insertSpaces } = options;
  const source = doc.getText();
  const blank = text => text.replace(/[^\r\n]/g, ' ');
  const text = blank(source.slice(0, part.start)) + source.slice(part.start, part.end) + blank(source.slice(part.end));
  const from = doc.positionAt(start), to = doc.positionAt(end);
  const indent = steps(doc, from.line, tabSize), edits = [];
  if (to.line > from.line && !source.slice(end - to.character, end).trim()) {
    // The closing tag stays below the opening one.
    const line = { start: { line: to.line, character: 0 }, end: to };
    edits.push({ range: line, newText: insertSpaces ? ' '.repeat(indent * tabSize) : '\t'.repeat(indent) });
    end -= to.character;
  }
  for (const { span, newText } of format(text, start, end, indent + 1, options, part.mode)) {
    edits.push({ range: { start: doc.positionAt(span.start), end: doc.positionAt(span.start + span.length) }, newText });
  }
  return edits;
}

/**
 * Formats a page with its scripts, as VS Code does it: first the markup, then
 * each script at its new place, and one edit for all of it.
 */
export async function format(service, doc, range, options) {
  const text = doc.getText();
  const scripts = doc => regions(service, doc)
    .filter(part => options.scripts && !part.attribute && (part.mode === 'javascript' || part.mode === 'typescript'));
  let start = range ? doc.offsetAt(range.start) : 0, end = range ? doc.offsetAt(range.end) : text.length;
  if (end < text.length && doc.positionAt(end).character === 0) {
    // Whoever selects lines does not mean the one after them.
    while (end > start && isEnd(text[end - 1])) end--;
  }
  const first = scripts(doc).find(part => part.start <= start && start < part.end);
  const result = [];
  if (first) {
    const stop = Math.min(first.end, end);
    result.push(...await script(doc, first, start, stop, options));
    if (stop === end) return result;
    start = stop;
  }
  const whole = { start: doc.positionAt(start), end: doc.positionAt(end) };
  const edits = service.format(doc, whole, options);
  let content = TextDocument.applyEdits(doc, edits);
  if (options.insertFinalNewline && end === text.length && !content.endsWith('\n')) {
    content += '\n';
    edits.push({ range: { start: whole.end, end: whole.end }, newText: '\n' });
  }
  const after = text.length - end;
  const page = TextDocument.create(doc.uri, doc.languageId, doc.version, content);
  const inner = [];
  for (const part of scripts(page)) {
    const from = Math.max(part.start, start), to = Math.min(part.end, content.length - after);
    if (from < to) inner.push(...await script(page, part, from, to, options));
  }
  if (!inner.length) return [...result, ...edits];
  const formatted = TextDocument.applyEdits(page, inner);
  return [...result, { range: whole, newText: formatted.slice(start, formatted.length - after) }];
}
