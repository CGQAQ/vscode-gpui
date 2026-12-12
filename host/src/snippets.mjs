import { basename, dirname, parse } from 'node:path';
import { Placeholder, SnippetParser, TextmateSnippet, Variable } from 'vs/editor/contrib/snippet/browser/snippetParser.js';

const lf = text => text.replace(/\r\n|\r/g, '\n');
const maxBytes = 16 * 1024 * 1024;

// The parser clones linked defaults before returning. Count the cloned
// markers as they are attached, so recursive references cannot build an
// unbounded tree before we get a chance to check the rendered byte count.
class BoundedSnippet extends TextmateSnippet {
  remaining = 32768;
  replace(child, replacements) {
    const count = marker => {
      if (--this.remaining < 0) throw new Error('Snippet contains too many linked markers');
      for (const nested of marker.children) count(nested);
    };
    for (const marker of replacements) count(marker);
    super.replace(child, replacements);
  }
}

function validate(template, selectedText) {
  if (Buffer.byteLength(template) > 1024 * 1024 || !template.isWellFormed() || template.includes('\0')) {
    throw new Error('Invalid or oversized snippet template');
  }
  let markers = 0;
  for (const _ of template.matchAll(/\$(?=[\w{])/g)) {
    if (++markers > 4096) throw new Error('Snippet contains too many markers');
  }
  // The parser treats malformed transforms as literal text. Reject those
  // too when they would overwrite the selection they were meant to use.
  if (selectedText && /(?:^|[^\\])(?:\\\\)*\$\{(?:SELECTION|TM_SELECTED_TEXT)\//.test(template)) {
    throw new Error('Snippet selection transforms are unsupported');
  }
  return markers;
}

function variables({ path, lineIndex, currentLine, cursorIndex }) {
  return {
    CURSOR_INDEX: cursorIndex == null ? undefined : String(cursorIndex),
    CURSOR_NUMBER: cursorIndex == null ? undefined : String(cursorIndex + 1),
    TM_FILENAME: path && basename(path),
    TM_FILENAME_BASE: path && parse(path).name,
    TM_FILEPATH: path,
    TM_DIRECTORY: path && dirname(path),
    TM_DIRECTORY_BASE: path && basename(dirname(path)),
    TM_CURRENT_LINE: currentLine,
    TM_LINE_INDEX: lineIndex == null ? undefined : String(lineIndex),
    TM_LINE_NUMBER: lineIndex == null ? undefined : String(lineIndex + 1),
  };
}

export function expandSnippet(template, context = {}) {
  return expandFragments([{ template, context }]);
}

// A workspace edit can put one field in several noncontiguous ranges. Parse
// into a single tree for forward references and linked defaults. The boundary
// objects separate fragments even when their first and last nodes are text.
// Literal gaps never pass through the snippet parser.
export function expandFragments(fragments) {
  if (fragments.length > 512) throw new Error('Too many snippet edits');
  const parser = new SnippetParser();
  const snippet = new BoundedSnippet();
  const boundaries = new Map();
  let markers = 0;
  for (const fragment of fragments) {
    const { template, context } = fragment;
    markers += validate(template, context.selectedText);
    if (markers > 4096) throw new Error('Too many snippet markers');
    const boundary = new Variable('');
    boundaries.set(boundary, fragment);
    snippet.appendChild(boundary);
    parser.parseFragment(lf(template), snippet);
  }
  parser.ensureFinalTabstop(snippet, true, true);

  let selection, values, indent;
  const parts = [];
  const tabstops = [];
  const seen = new Set();
  let choiceBudget = 64 * 1024;
  function addChoices(stop, choice) {
    if (!stop.index || seen.has(stop.index)) return;
    seen.add(stop.index);
    if (!choice || choice.options.length < 2 || choice.options.length > 128) return;
    // Code - OSS has decoded escaped commas, pipes and backslashes. Keep
    // the full set or omit it, leaving the first option as editable text.
    const choices = [];
    let size = 0;
    for (const { value } of choice.options) {
      const length = Buffer.byteLength(value);
      size += length;
      if (length > 1024 || size > choiceBudget || /[\r\n\u0085\u2028\u2029]/.test(value)) return;
      choices.push(value);
    }
    choiceBudget -= size;
    stop.choices = choices;
  }

  let offset = 0, bytes = 0, valid = true, final = false;
  let whitespace = '', leading = true;
  function append(value, padding = '') {
    bytes += Buffer.byteLength(value);
    if (bytes > maxBytes) throw new Error('Expanded snippet exceeds 16 MiB');
    if (padding && value.includes('\n')) {
      for (let i = value.indexOf('\n'); i >= 0; i = value.indexOf('\n', i + 1)) {
        bytes += padding.length; // Only spaces and tabs.
        if (bytes > maxBytes) throw new Error('Expanded snippet exceeds 16 MiB');
      }
      value = value.replace(/\n/g, '\n' + padding);
    }
    const lineStart = value.lastIndexOf('\n') + 1;
    if (lineStart) {
      whitespace = '';
      leading = true;
    }
    if (leading) {
      const spaces = /^[ \t]*/.exec(value.slice(lineStart))[0];
      whitespace += spaces;
      leading = lineStart + spaces.length === value.length;
    }
    parts.push(value);
    offset += value.length;
  }

  // Render once, recording UTF-16 spans after all substitutions and
  // indentation. Insert selection text literally, never as snippet syntax.
  function render(marker, nested = false) {
    const selected = marker instanceof Variable && (marker.name === 'TM_SELECTED_TEXT' || marker.name === 'SELECTION');
    if (marker.transform) {
      if (selected && selection) throw new Error('Snippet selection transforms are unsupported');
      valid = false;
    } else if (selected && selection) {
      // The selected lines already contain their original indentation.
      return append(selection, whitespace.startsWith(indent) ? whitespace.slice(indent.length) : whitespace);
    } else if (marker instanceof Variable && Object.hasOwn(values, marker.name)) {
      const value = values[marker.name];
      if (value !== undefined) return append(value);
    }
    let stop;
    if (valid && marker instanceof Placeholder) {
      const { index } = marker;
      if (nested || tabstops.length >= 512 || !Number.isSafeInteger(index) || index > 0xffff_ffff || (index === 0 && final)) {
        valid = false;
      } else {
        if (index === 0) final = true;
        stop = { index, start: offset };
        addChoices(stop, marker.choice);
        tabstops.push(stop);
      }
    }
    if (marker.len()) append(marker.toString(), indent);
    for (const child of marker.children) render(child, nested || marker instanceof Placeholder);
    if (stop) stop.end = offset;
  }
  for (const child of snippet.children) {
    const fragment = boundaries.get(child);
    if (fragment) {
      const { before, context } = fragment;
      if (before) append(lf(before));
      indent = context.indent ?? '';
      whitespace = indent;
      leading = true;
      selection = context.selectedText ? lf(context.selectedText) : undefined;
      values = variables(context);
    } else {
      render(child);
    }
  }
  const text = parts.join('');
  return valid && final ? { text, tabstops } : { text };
}

// Convert the insertion point only once, after earlier edits (e.g. imports)
// have been included. JavaScript string offsets already count UTF-16 units.
export function absoluteTabstops(tabstops, text, insertion = text.length) {
  if (!tabstops) return undefined;
  const base = text.slice(0, insertion).replace(/\r\n/g, '\n').length;
  return tabstops.map(stop => ({ ...stop, start: base + stop.start, end: base + stop.end }));
}
