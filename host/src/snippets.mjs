import syntax from './comment-syntax.json' with { type: 'json' };
import { basename, dirname, parse, relative } from 'node:path';
import { normalizeIndentation } from 'vs/editor/common/core/misc/indentation.js';
import { Placeholder, TextmateSnippet, Variable } from 'vs/editor/contrib/snippet/browser/snippetParser.js';
import {
  RandomBasedVariableResolver, TimeBasedVariableResolver, WorkspaceBasedVariableResolver,
} from 'vs/editor/contrib/snippet/browser/snippetVariables.js';
import { containingFolder } from './workspace.mjs';
import { CheckedParser, describeTransform, padLines, replaceMatches, timedRender } from './snippet-transforms.mjs';

const lf = text => text.replace(/\r\n|\r/g, '\n');
const maxBytes = 16 * 1024 * 1024;

/** Added to a context, it keeps the whitespace of the template. */
export const asWritten = { indent: '', indentation: undefined };

// The parser clones linked defaults before returning. Count the cloned
// markers as they are attached, so recursive references cannot build an
// unbounded tree before we get a chance to check the rendered byte count.
class BoundedSnippet extends TextmateSnippet {
  remaining = 32768;
  replace(child, replacements) {
    const count = marker => {
      if (--this.remaining < 0) throw new Error('Snippet contains too many linked markers');
      if (marker.transform) count(marker.transform);
      for (const nested of marker.children) count(nested);
    };
    for (const marker of replacements) count(marker);
    super.replace(child, replacements);
  }
}

function validate(template) {
  if (Buffer.byteLength(template) > 1024 * 1024 || !template.isWellFormed() || template.includes('\0')) {
    throw new Error('Invalid or oversized snippet template');
  }
  let markers = 0;
  for (const _ of template.matchAll(/\$(?=[\w{])/g)) {
    if (++markers > 4096) throw new Error('Snippet contains too many markers');
  }
  return markers;
}

function variables({ path, lineIndex, currentLine, currentWord, cursorIndex = 0, workspace, languageId, comments, clipboard }) {
  const folder = workspace && path && containingFolder(workspace.folders, path);
  const { line: LINE_COMMENT, block = [] } = comments ?? syntax[languageId] ?? {};
  const [BLOCK_COMMENT_START, BLOCK_COMMENT_END] = block;
  return {
    LINE_COMMENT, BLOCK_COMMENT_START, BLOCK_COMMENT_END, CLIPBOARD: clipboard,
    CURSOR_INDEX: String(cursorIndex),
    CURSOR_NUMBER: String(cursorIndex + 1),
    TM_CURRENT_WORD: currentWord,
    RELATIVE_FILEPATH: folder ? relative(folder.uri.fsPath, path) : path,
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
  const parser = new CheckedParser();
  const snippet = new BoundedSnippet();
  const boundaries = new Map();
  let markers = 0;
  for (const fragment of fragments) {
    const { template } = fragment;
    markers += validate(template);
    if (markers > 4096) throw new Error('Too many snippet markers');
    const boundary = new Variable('');
    boundaries.set(boundary, fragment);
    snippet.appendChild(boundary);
    parser.parseFragment(lf(template), snippet);
  }
  parser.ensureFinalTabstop(snippet, true, true);

  const render = () => renderSnippet(snippet, boundaries);
  return parser.hasTransforms ? timedRender(render, fragments[0].context.deadline) : render();
}

function renderSnippet(snippet, boundaries) {
  let selection, values, indent, indentation, workspace;
  const time = new TimeBasedVariableResolver();
  const random = new RandomBasedVariableResolver();
  const defaults = new Map();
  const parts = [];
  let tabstops = [];
  const seen = new Set();
  let choiceBudget = 64 * 1024, transformBudget = 64 * 1024;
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

  let offset = 0, bytes = 0, valid = true;
  let whitespace = '', leading = true, last = '';
  // The template can use tabs. The file gets its own indentation.
  function indented(value) {
    value = padLines(value, indent, maxBytes - bytes);
    if (!indentation) return value;
    const { tabSize, indentSize, insertSpaces } = indentation;
    const first = !last || last === '\n' ? 0 : 1;
    return value.split('\n').map((line, i) =>
      i < first ? line : normalizeIndentation(line, indentSize ?? tabSize, insertSpaces)).join('\n');
  }

  // Like Code - OSS, a variable only counts with its default for the
  // indentation of what follows.
  function append(value, written = value) {
    bytes += Buffer.byteLength(value);
    if (bytes > maxBytes) throw new Error('Expanded snippet exceeds 16 MiB');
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
    last = written.at(-1) ?? last;
  }

  // Render once, recording UTF-16 spans after all substitutions and
  // indentation. Insert selection text literally, never as snippet syntax.
  function render(marker, depth = 0) {
    if (marker instanceof Variable) {
      let value;
      if (marker.name === 'TM_SELECTED_TEXT' || marker.name === 'SELECTION') {
        // Pad before matching, without duplicating the original indentation.
        if (selection) value = padLines(selection, whitespace.startsWith(indent) ? whitespace.slice(indent.length) : whitespace, maxBytes);
      } else if (Object.hasOwn(values, marker.name)) {
        value = values[marker.name];
      } else {
        value = time.resolve(marker) ?? random.resolve(marker) ?? workspace?.resolve(marker);
      }
      if (marker.transform) value = replaceMatches(marker.transform, value ?? '', maxBytes - bytes);
      if (value !== undefined) return append(value, marker.children.join(''));
    }
    let stop;
    if (valid && marker instanceof Placeholder) {
      const { index } = marker;
      if (tabstops.length >= 512 || !Number.isSafeInteger(index) || index > 0xffff_ffff) {
        valid = false;
      } else {
        stop = { index, start: offset, ...depth && { depth } };
        // Keep transformed occurrences linked while the field is active.
        // The native editor sends their current text back on Tab/Shift+Tab.
        if (index && marker.transform) {
          stop.transform = describeTransform(marker.transform, indent);
          transformBudget -= Buffer.byteLength(JSON.stringify(stop.transform));
          if (transformBudget < 0) throw new Error('Snippet placeholder transforms exceed 64 KiB');
        }
        addChoices(stop, marker.choice);
        tabstops.push(stop);
      }
    }
    // Do not regenerate a random or context-dependent default on every
    // linked occurrence. The native editor expects identical initial spans.
    const source = stop?.index && marker.children.map(child => child.toTextmateString()).join('');
    const known = stop?.index && defaults.get(stop.index);
    if (known?.source === source && known) {
      const from = offset;
      append(known.text);
      stop.end = offset;
      for (const field of known.fields) {
        const at = { start: from + field.start, end: from + field.end, depth: depth + field.depth };
        tabstops.push({ ...field, ...at });
      }
      valid &&= tabstops.length <= 512;
      return;
    }
    const first = parts.length, inner = tabstops.length;
    if (marker.len()) append(indented(marker.toString()));
    for (const child of marker.children) render(child, depth + (marker instanceof Placeholder ? 1 : 0));
    if (!stop) return;
    stop.end = offset;
    if (!valid || !stop.index) return;
    const relative = ({ choices, ...field }) =>
      ({ ...field, start: field.start - stop.start, end: field.end - stop.start, depth: field.depth - depth });
    if (!known) defaults.set(stop.index, { source, text: parts.slice(first).join(''), fields: tabstops.slice(inner).map(relative) });
  }
  for (const child of snippet.children) {
    const fragment = boundaries.get(child);
    if (fragment) {
      const { before, context } = fragment;
      if (before) append(lf(before));
      if (child === snippet.children[0]) last = '';
      indent = context.indent ?? '';
      indentation = context.indentation;
      whitespace = indent;
      leading = true;
      selection = context.selectedText ? lf(context.selectedText) : undefined;
      values = variables(context);
      const layout = context.workspace;
      workspace = layout && new WorkspaceBasedVariableResolver({
        getWorkspace: () => ({ ...layout, uri: layout.folders.length === 1 ? layout.folders[0].uri : undefined }),
      });
    } else {
      render(child);
    }
  }
  const text = parts.join('');
  if (!valid) return { text };
  // Text with nothing but a cursor behind it needs no fields.
  const [only, ...others] = tabstops;
  if (only && !others.length && !only.index && only.end === text.length && snippet.rightMostDescendant instanceof Placeholder) {
    tabstops = [{ ...only, alone: true }];
  }
  return { text, tabstops };
}

// Convert the insertion point only once, after earlier edits (e.g. imports)
// have been included. JavaScript string offsets already count UTF-16 units.
export function absoluteTabstops(tabstops, text, insertion = text.length, cursor = 0) {
  if (!tabstops) return undefined;
  const base = text.slice(0, insertion).replace(/\r\n/g, '\n').length;
  return tabstops.map(stop => ({ ...stop, start: base + stop.start, end: base + stop.end, ...cursor && { cursor } }));
}
